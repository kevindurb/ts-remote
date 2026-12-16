// Status page. Polls the loopback API; the host is the only reader.

const elements = {
  version: document.getElementById('version'),
  url: document.getElementById('url'),
  qr: document.getElementById('qr'),
  serve: document.getElementById('serve'),
  command: document.getElementById('command'),
  session: document.getElementById('session'),
  actions: document.getElementById('actions'),
  approve: document.getElementById('approve'),
  deny: document.getElementById('deny'),
  end: document.getElementById('end'),
  node: document.getElementById('node'),
  tailscale: document.getElementById('tailscale'),
  uptime: document.getElementById('uptime'),
  permissions: document.getElementById('permissions'),
  quit: document.getElementById('quit'),
};

let pendingId = null;

function describeServe(serve) {
  switch (serve.state) {
    case 'registered':
      return 'Published through Tailscale serve.';
    case 'denied':
      return 'Serve registration was denied; serving on the tailnet address only.';
    case 'off':
      return 'Serve registration is off in the configuration.';
    default:
      return `Serve registration failed: ${serve.message ?? 'unknown error'}`;
  }
}

function render(status) {
  elements.version.textContent = `version ${status.version} on ${status.os}`;
  elements.url.textContent = status.url ?? status.local_url;
  elements.qr.innerHTML = status.qr_svg ?? '';
  elements.serve.textContent = describeServe(status.serve);
  if (status.serve.command) {
    elements.command.hidden = false;
    elements.command.textContent = status.serve.command;
  } else {
    elements.command.hidden = true;
  }

  if (status.tailnet) {
    elements.node.textContent = status.tailnet.dns_name;
    elements.tailscale.textContent = status.tailnet.version ?? 'unknown';
  }

  elements.uptime.textContent = `${status.uptime_secs}s`;

  elements.permissions.replaceChildren();
  for (const permission of status.permissions ?? []) {
    const item = document.createElement('li');
    item.className = permission.ready ? 'ready' : 'blocked';
    const label = document.createElement('strong');
    label.textContent = permission.label;
    item.append(label, document.createTextNode(` — ${permission.detail}`));
    elements.permissions.append(item);
  }

  if (status.session) {
    const session = status.session;
    pendingId = session.state === 'pending' ? session.id : null;
    elements.session.textContent =
      session.state === 'pending'
        ? `${session.peer} is requesting control (${session.requested_secs}s).`
        : `${session.peer} is controlling this machine.`;
    elements.actions.hidden = false;
    elements.approve.hidden = session.state !== 'pending';
    elements.deny.hidden = session.state !== 'pending';
    elements.end.hidden = session.state !== 'active';
  } else {
    pendingId = null;
    elements.session.textContent = 'No session. Open the address from another device.';
    elements.actions.hidden = true;
  }
}

async function refresh() {
  try {
    const response = await fetch('/api/status', { cache: 'no-store' });
    if (response.ok) render(await response.json());
  } catch {
    elements.serve.textContent = 'The agent is not answering.';
  }
}

async function decide(path) {
  await fetch(path, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ id: pendingId }),
  });
  await refresh();
}

elements.approve.addEventListener('click', () => decide('/api/approve'));
elements.deny.addEventListener('click', () => decide('/api/deny'));
elements.end.addEventListener('click', async () => {
  await fetch('/api/end', { method: 'POST' });
  await refresh();
});
elements.quit.addEventListener('click', async () => {
  await fetch('/api/quit', { method: 'POST' });
  document.body.classList.add('gone');
  elements.session.textContent = 'Agent stopped.';
});

refresh();
setInterval(refresh, 1000);
