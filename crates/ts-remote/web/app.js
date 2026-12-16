// Browser client. Plain ES module, no build step, no third-party requests.

const params = new URLSearchParams(location.search);
const demo = params.get('state');
const mobile = /Android|iPhone|iPad|iPod|Mobile|Silk|Kindle/i.test(navigator.userAgent);

const elements = {
  state: document.getElementById('state'),
  detail: document.getElementById('detail'),
  path: document.getElementById('path'),
  cancel: document.getElementById('cancel'),
  stats: document.getElementById('stats'),
  limits: document.getElementById('limits'),
  fps: document.getElementById('stat-fps'),
  bitrate: document.getElementById('stat-bitrate'),
  resolution: document.getElementById('stat-resolution'),
  rtt: document.getElementById('stat-rtt'),
  dropped: document.getElementById('stat-dropped'),
  target: document.getElementById('stat-target'),
  estimate: document.getElementById('stat-estimate'),
  serverDrops: document.getElementById('stat-drops'),
  codec: document.getElementById('stat-codec'),
  statsPath: document.getElementById('stat-path'),
  video: document.getElementById('screen'),
  cursor: document.getElementById('cursor'),
  overlay: document.getElementById('overlay'),
};

const STATES = {
  waiting: ['Waiting for approval', 'The host must approve this request.'],
  streaming: ['Streaming', 'The desktop is live.'],
  refused: ['Refused', 'The host refused control.'],
  busy: ['Busy', 'Another device is controlling this machine.'],
  'permission-blocked': [
    'Permission blocked',
    'The host is missing a permission it needs to share the screen.',
  ],
  locked: ['Host locked', 'The desktop is locked; streaming resumes after unlock.'],
  disconnected: ['Disconnected', 'The connection to the host was lost.'],
};

let socket = null;
let pc = null;
let token = sessionStorage.getItem('ts-remote-token');
let attempts = 0;
let stopped = false;
let reconnectTimer = null;
let statsTimer = null;
let lastBytes = 0;
let lastSampleAt = 0;

function setState(title, message) {
  elements.state.textContent = title;
  elements.detail.textContent = message;
  window.__state = { title, message };
}

function show(title, message) {
  setState(title, message);
  elements.overlay.hidden = false;
}

function hideOverlay() {
  elements.overlay.hidden = true;
}

function setPath(kind, relay) {
  const text =
    kind === 'relayed'
      ? `relayed through ${relay ?? 'DERP'}`
      : kind === 'direct'
        ? 'direct path'
        : kind === 'offline'
          ? 'host is offline'
          : '';
  elements.path.textContent = text;
  elements.statsPath.textContent = text || '—';
  window.__path = { kind, relay };
}

function showLimits(visible) {
  elements.limits.hidden = !visible;
}

/* Demonstrating one state without a session: /client?state=busy and friends. */
if (mobile) {
  show(
    'Mobile browsers are not supported',
    'Open this address from a desktop browser in this version.',
  );
} else if (demo) {
  const [title, message] = STATES[demo] ?? ['Unknown state', demo];
  show(title, message);
} else {
  start();
}

function start() {
  connect(false);

  elements.cancel.addEventListener('click', () => {
    stop();
    show('Request cancelled', 'No input reached the host.');
  });
}

function socketUrl(resume) {
  const scheme = location.protocol === 'https:' ? 'wss' : 'ws';
  const query = resume && token ? `?resume=${encodeURIComponent(token)}` : '';
  return `${scheme}://${location.host}/ws${query}`;
}

function connect(resume) {
  socket = new WebSocket(socketUrl(resume));
  window.__ws = socket;

  socket.onopen = () => {
    if (!resume) show('Requesting control', 'Waiting for the host.');
  };
  socket.onmessage = (event) => {
    handleMessage(event).catch((error) => show('Client error', String(error)));
  };
  socket.onclose = () => {
    if (!stopped) scheduleReconnect();
  };
  socket.onerror = () => {};
}

function scheduleReconnect() {
  if (reconnectTimer !== null) return;
  if (attempts >= 6) {
    stop();
    show('Disconnected', 'The host did not come back.');
    return;
  }
  const delay = Math.min(8000, 500 * 2 ** attempts);
  attempts += 1;
  show(
    'Reconnecting',
    `Attempt ${attempts} in ${Math.round(delay / 1000)}s, resuming the approved session.`,
  );
  reconnectTimer = setTimeout(() => {
    reconnectTimer = null;
    connect(Boolean(token));
  }, delay);
}

async function handleMessage(event) {
  let message;
  try {
    message = JSON.parse(event.data);
  } catch {
    return;
  }

  switch (message.type) {
    case 'pending':
      elements.cancel.hidden = false;
      show('Waiting for approval', 'The host must approve this request.');
      break;

    case 'approved':
      token = message.token ?? null;
      if (token) sessionStorage.setItem('ts-remote-token', token);
      attempts = 0;
      stopped = false;
      elements.cancel.hidden = true;
      await startMedia();
      break;

    case 'answer': {
      if (pc) await pc.setRemoteDescription(message.sdp);
      break;
    }

    case 'path':
      setPath(message.path, message.relay);
      break;

    case 'quality': {
      window.__quality = {
        fps: message.fps,
        estimateBps: message.estimate_bps,
        dropped: message.dropped,
      };
      elements.target.textContent = `${message.fps} fps`;
      elements.estimate.textContent = message.estimate_bps
        ? `${(message.estimate_bps / 1e6).toFixed(2)} Mbit/s`
        : '—';
      elements.serverDrops.textContent = String(message.dropped);
      break;
    }

    case 'permission-blocked':
      show('Permission blocked', message.reason ?? STATES['permission-blocked'][1]);
      break;

    case 'locked':
      show('Host locked', message.reason ?? STATES.locked[1]);
      break;

    case 'refused':
    case 'busy':
      stop();
      show(
        message.type === 'busy' ? 'Busy' : 'Refused',
        message.reason ?? STATES[message.type][1],
      );
      break;

    case 'ended':
      stop();
      show('Session ended', message.reason ?? 'The host ended the session.');
      break;
  }
}

async function startMedia() {
  closePeer();

  pc = new RTCPeerConnection({ iceServers: [] });
  window.__pc = pc;

  pc.addTransceiver('video', { direction: 'recvonly' });

  const cursorChannel = pc.createDataChannel('cursor', { ordered: true });
  cursorChannel.onmessage = (event) => drawCursor(event.data);
  pc.ontrack = (event) => {
    elements.video.srcObject = event.streams[0];
    elements.video.play().catch((error) => show('Playback blocked', String(error)));
    setState('Streaming', 'The desktop is live.');
    hideOverlay();
    showLimits(true);
    startStats();
  };
  pc.onicecandidate = (event) => {
    if (event.candidate) {
      socket.send(
        JSON.stringify({ type: 'candidate', candidate: event.candidate.candidate }),
      );
    }
  };
  pc.onconnectionstatechange = () => {
    if (pc.connectionState === 'failed') {
      // The websocket may still be healthy, but without media there is nothing
      // to show. Closing it lets the reconnect path rebuild the session.
      socket.close();
    }
  };

  show('Negotiating', 'Exchanging session description.');
  const offer = await pc.createOffer();
  await pc.setLocalDescription(offer);
  socket.send(JSON.stringify({ type: 'offer', sdp: pc.localDescription }));
}

function stop() {
  stopped = true;
  attempts = 0;
  if (reconnectTimer !== null) {
    clearTimeout(reconnectTimer);
    reconnectTimer = null;
  }
  stopStats();
  closePeer();
  if (socket) {
    socket.onclose = null;
    socket.close();
    socket = null;
  }
  sessionStorage.removeItem('ts-remote-token');
  token = null;
  showLimits(false);
}

function drawCursor(raw) {
  let message;
  try {
    message = JSON.parse(raw);
  } catch {
    return;
  }
  const { x, y, shape } = message;
  if (typeof x !== 'number' || typeof y !== 'number') return;

  const video = elements.video;
  const rect = video.getBoundingClientRect();
  const videoAspect = (video.videoWidth || 16) / (video.videoHeight || 9);
  const boxAspect = rect.width / rect.height;
  let width = rect.width;
  let height = rect.height;
  let left = rect.left;
  let top = rect.top;
  if (boxAspect > videoAspect) {
    width = rect.height * videoAspect;
    left += (rect.width - width) / 2;
  } else {
    height = rect.width / videoAspect;
    top += (rect.height - height) / 2;
  }

  elements.cursor.style.left = `${left + x * width}px`;
  elements.cursor.style.top = `${top + y * height}px`;
  elements.cursor.dataset.shape = shape ?? 'default';
  elements.cursor.hidden = false;
  window.__cursor = { x, y, shape, screenX: left + x * width, screenY: top + y * height };
}

function closePeer() {
  if (pc) {
    pc.onicecandidate = null;
    pc.ontrack = null;
    pc.close();
    pc = null;
  }
  elements.video.srcObject = null;
  elements.cursor.hidden = true;
  delete window.__quality;
  delete window.__cursor;
}

function startStats() {
  elements.stats.hidden = false;
  lastBytes = 0;
  lastSampleAt = performance.now();
  if (statsTimer !== null) clearInterval(statsTimer);
  statsTimer = setInterval(sampleStats, 1000);
}

function stopStats() {
  if (statsTimer !== null) {
    clearInterval(statsTimer);
    statsTimer = null;
  }
  elements.stats.hidden = true;
}

async function sampleStats() {
  if (!pc) return;
  const report = await pc.getStats();
  const inbound = [];
  const pairs = [];
  const codecs = new Map();

  report.forEach((stat) => {
    if (stat.type === 'inbound-rtp' && stat.kind === 'video') inbound.push(stat);
    if (stat.type === 'candidate-pair') pairs.push(stat);
    if (stat.type === 'codec') codecs.set(stat.id, stat);
  });

  const stream = inbound[0];
  if (!stream) return;

  const now = performance.now();
  const seconds = (now - lastSampleAt) / 1000;
  const bytes = stream.bytesReceived ?? 0;
  const bitrate = lastBytes > 0 && seconds > 0 ? ((bytes - lastBytes) * 8) / seconds : 0;
  lastBytes = bytes;
  lastSampleAt = now;

  const pair = pairs.find((candidate) => candidate.nominated) ?? pairs[0];
  const rtt = pair?.currentRoundTripTime;
  const codec = codecs.get(stream.codecId);

  elements.fps.textContent = `${stream.framesPerSecond ?? 0} fps`;
  elements.bitrate.textContent = bitrate > 0 ? `${(bitrate / 1e6).toFixed(2)} Mbit/s` : '—';
  elements.resolution.textContent =
    stream.frameWidth && stream.frameHeight
      ? `${stream.frameWidth}×${stream.frameHeight}`
      : '—';
  elements.rtt.textContent = rtt === undefined ? '—' : `${(rtt * 1000).toFixed(1)} ms`;
  elements.dropped.textContent = String(stream.framesDropped ?? 0);
  elements.codec.textContent = codec ? codec.mimeType.replace('video/', '') : '—';

  window.__stats = {
    fps: stream.framesPerSecond ?? 0,
    bitrate,
    width: stream.frameWidth ?? 0,
    height: stream.frameHeight ?? 0,
    rttMs: rtt === undefined ? null : rtt * 1000,
    dropped: stream.framesDropped ?? 0,
  };
}
