//! WebRTC media transport, backed by `str0m`.
//!
//! The session is sans-IO: this module owns the UDP socket and drives the
//! `Rtc` to its next timeout after every input, as the library requires.
//! Until the capture pipeline lands, it sends the bundled synthetic H.264
//! access units as a test track, which is enough to prove negotiation and
//! render a first frame.

use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use str0m::bwe::{Bitrate, BweKind};
use str0m::change::SdpOffer;
use str0m::channel::ChannelId;
use str0m::format::Codec;
use str0m::media::{Frequency, MediaKind, MediaTime, Mid, Pt};
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, Input, Output, Rtc, RtcError};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};

const BITSTREAM: &[u8] = include_bytes!("../assets/synthetic.h264");
/// RTP clock ticks per frame at 30 fps and 90 kHz.
const TICKS_PER_FRAME: u64 = 3_000;
/// Highest frame rate the test track offers.
const MAX_FPS: u32 = 30;
/// Floor when the transport estimate collapses; below this the session is not
/// worth showing.
const MIN_FPS: u32 = 5;
/// Bits per second the bundled test track needs at 30 fps.
const TEST_STREAM_BITRATE_BPS: u64 = 300_000;
/// Starting estimate handed to the bandwidth estimator.
const BWE_INITIAL_BPS: u64 = 4_000_000;
/// Capacity the estimator probes back toward.
const BWE_DESIRED_BPS: u64 = 2_000_000;

/// Something the server needs to know about the media session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// ICE and DTLS are up; frames flow.
    Connected,
    /// The adaptation target changed.
    Quality(Quality),
    /// The session stopped for this reason.
    Closed(String),
}

/// What the agent currently sends, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quality {
    pub target_fps: u32,
    pub estimate_bps: u64,
    /// Frames skipped because the send cadence fell behind.
    pub dropped: u64,
}

/// A negotiated media session.
pub struct Session {
    rtc: Rtc,
    socket: UdpSocket,
    local_addr: SocketAddr,
    timeout: Option<Instant>,
    mid: Option<Mid>,
    pt: Option<Pt>,
    connected: bool,
    target_fps: u32,
    estimate_bps: Option<u64>,
    dropped: u64,
    quality_dirty: bool,
    cursor_channel: Option<ChannelId>,
}

impl Session {
    /// Accept an offer and return the answer to send back.
    ///
    /// # Errors
    /// Fails when the offer is not acceptable or no UDP socket can be bound.
    pub async fn accept(offer: SdpOffer, bind: IpAddr) -> Result<(Self, String), RtcError> {
        // Binding the media socket to the exact advertised address lets the
        // kernel deliver datagrams to the candidate the peer chose; passing a
        // wildcard address here would break str0m's candidate correlation.
        let socket = UdpSocket::bind(SocketAddr::new(bind, 0)).await?;
        let local_addr = socket.local_addr()?;

        let mut rtc = Rtc::builder()
            .enable_bwe(Some(Bitrate::bps(BWE_INITIAL_BPS)))
            .build(Instant::now());
        // Tell the estimator what to probe for: sustain the stream, and try to
        // grow back to full quality when capacity returns.
        rtc.bwe().set_bitrate(
            Bitrate::bps(50_000),
            Bitrate::bps(BWE_DESIRED_BPS),
        );
        rtc.add_local_candidate(Candidate::host(local_addr, "udp")?);

        let answer = rtc.sdp_api().accept_offer(offer)?;
        let answer = serde_json::to_string(&answer)
            .map_err(|error| RtcError::Io(std::io::Error::other(error)))?;

        Ok((
            Self {
                rtc,
                socket,
                local_addr,
                timeout: None,
                mid: None,
                pt: None,
                connected: false,
                target_fps: MAX_FPS,
                estimate_bps: None,
                dropped: 0,
                quality_dirty: false,
                cursor_channel: None,
            },
            answer,
        ))
    }

    /// Run until the peer disappears, the session fails, or `cancel` fires.
    pub async fn run(
        mut self,
        mut cancel: oneshot::Receiver<()>,
        mut candidates: mpsc::UnboundedReceiver<String>,
        notices: mpsc::UnboundedSender<Notice>,
    ) {
        let frames = access_units(BITSTREAM);
        if frames.is_empty() {
            let _ = notices.send(Notice::Closed("test bitstream is empty".into()));
            return;
        }

        if let Err(error) = self.drive().await {
            let _ = notices.send(Notice::Closed(error.to_string()));
            return;
        }

        let start = Instant::now();
        // Source clock: the test track is 30 fps; the send gate opens at the
        // adapted rate, and skipped source frames are counted as drops.
        let mut next_slot = start + interval_for(MAX_FPS);
        let mut next_allowed = start;
        let mut buf = vec![0_u8; 2048];

        loop {
            let timeout_at = self.timeout.map(tokio::time::Instant::from_std);

            tokio::select! {
                _ = &mut cancel => {
                    let _ = notices.send(Notice::Closed("client disconnected".into()));
                    return;
                }
                Some(line) = candidates.recv() => {
                    match Candidate::from_sdp_string(&line) {
                        Ok(candidate) => {
                            tracing::info!("remote candidate: {}", candidate.to_sdp_string());
                            self.rtc.add_remote_candidate(candidate);
                        }
                        Err(error) => tracing::debug!("bad remote candidate: {error}"),
                    }
                }
                result = self.socket.recv_from(&mut buf) => {
                    match result {
                        Ok((len, source)) => {
                            tracing::trace!("udp recv {len} from {source}");
                            let now = Instant::now();
                            match Receive::new(Protocol::Udp, source, self.local_addr, &buf[..len]) {
                                Ok(receive) => {
                                    if let Err(error) = self.rtc.handle_input(Input::Receive(now, receive)) {
                                        let _ = notices.send(Notice::Closed(error.to_string()));
                                        return;
                                    }
                                }
                                Err(error) => tracing::debug!("undecodable datagram: {error}"),
                            }
                        }
                        Err(error) => {
                            let _ = notices.send(Notice::Closed(error.to_string()));
                            return;
                        }
                    }
                }
                () = sleep_until_opt(timeout_at), if timeout_at.is_some() => {
                    if let Err(error) = self.rtc.handle_input(Input::Timeout(Instant::now())) {
                        let _ = notices.send(Notice::Closed(error.to_string()));
                        return;
                    }
                }
                () = tokio::time::sleep_until(tokio::time::Instant::from_std(next_slot)),
                    if self.connected && self.mid.is_some() && self.pt.is_some() =>
                {
                    let now = Instant::now();
                    let slot = interval_for(MAX_FPS);
                    // More than two source slots late means the loop stalled;
                    // re-anchor instead of bursting a backlog.
                    let behind = now > next_slot + slot * 2;
                    match self.send_slot(now, start, &frames, next_slot, next_allowed) {
                        Ok(true) if !behind => {
                            next_allowed = next_slot + interval_for(self.target_fps);
                        }
                        Ok(_) => {
                            self.dropped += 1;
                            self.quality_dirty = true;
                            if behind {
                                next_allowed = next_slot + interval_for(self.target_fps);
                            }
                        }
                        Err(error) => {
                            let _ = notices.send(Notice::Closed(error.to_string()));
                            return;
                        }
                    }
                    self.send_cursor(now - start);
                    next_slot = if behind { now + slot } else { next_slot + slot };
                }
            }

            let was_connected = self.connected;
            if let Err(error) = self.drive().await {
                let _ = notices.send(Notice::Closed(error.to_string()));
                return;
            }
            if self.connected && !was_connected {
                let _ = notices.send(Notice::Connected);
            }
            self.report_quality(&notices);
        }
    }

    /// Send cursor position and shape over the data channel, if the client
    /// opened one. The synthetic path stands in until portal capture supplies
    /// real pointer metadata.
    fn send_cursor(&mut self, elapsed: Duration) {
        let Some(id) = self.cursor_channel else {
            return;
        };
        let seconds = elapsed.as_secs_f64();
        let x = 0.5 + 0.35 * (seconds * 1.7).sin();
        let y = 0.5 + 0.25 * (seconds * 3.4).sin();
        let shapes = ["default", "pointer", "text"];
        let shape = shapes[usize::try_from(elapsed.as_secs() / 2).unwrap_or(0) % shapes.len()];
        let message = format!(r#"{{"x":{x:.4},"y":{y:.4},"shape":"{shape}"}}"#);
        if let Some(mut channel) = self.rtc.channel(id) {
            let _ = channel.write(false, message.as_bytes());
        }
    }

    /// Write the source frame for `now` if the adapted gate is open.
    fn send_slot(
        &mut self,
        now: Instant,
        start: Instant,
        frames: &[Vec<u8>],
        next_slot: Instant,
        next_allowed: Instant,
    ) -> Result<bool, RtcError> {
        if next_slot < next_allowed {
            return Ok(false);
        }
        let (Some(mid), Some(pt)) = (self.mid, self.pt) else {
            return Ok(false);
        };
        let elapsed_ms = u64::try_from((now - start).as_millis()).unwrap_or(u64::MAX);
        let index = usize::try_from(elapsed_ms / 33).unwrap_or(0) % frames.len();
        let media_time = MediaTime::new(
            elapsed_ms.saturating_mul(TICKS_PER_FRAME / 33),
            Frequency::NINETY_KHZ,
        );
        self.rtc
            .writer(mid)
            .expect("media exists")
            .write(pt, now, media_time, frames[index].clone())?;
        Ok(true)
    }

    fn report_quality(&mut self, notices: &mpsc::UnboundedSender<Notice>) {
        if !self.quality_dirty {
            return;
        }
        self.quality_dirty = false;
        let _ = notices.send(Notice::Quality(Quality {
            target_fps: self.target_fps,
            estimate_bps: self.estimate_bps.unwrap_or(0),
            dropped: self.dropped,
        }));
    }

    async fn drive(&mut self) -> Result<(), RtcError> {
        loop {
            match self.rtc.poll_output()? {
                Output::Timeout(at) => {
                    self.timeout = Some(at);
                    return Ok(());
                }
                Output::Transmit(transmit) => {
                    tracing::trace!("udp send {} -> {}", transmit.contents.len(), transmit.destination);
                    if let Err(error) = self
                        .socket
                        .send_to(&transmit.contents, transmit.destination)
                        .await
                    {
                        tracing::warn!("udp send failed: {error}");
                    }
                }
                Output::Event(event) => self.handle_event(event),
            }
        }
    }

    fn handle_event(&mut self, event: Event) {
        match event {
            Event::MediaAdded(added) if added.kind == MediaKind::Video => {
                tracing::info!("media added: {:?}", added.mid);
                self.mid = Some(added.mid);
                self.pt = self
                    .rtc
                    .codec_config()
                    .params()
                    .iter()
                    .find(|params| params.spec().codec == Codec::H264)
                    .map(str0m::format::PayloadParams::pt);
            }
            Event::IceConnectionStateChange(state) => {
                tracing::info!("ice: {state:?}");
                self.connected = state.is_connected();
            }
            Event::ChannelOpen(id, label) if label == "cursor" => {
                tracing::info!("cursor data channel open: {id:?}");
                self.cursor_channel = Some(id);
            }
            Event::EgressBitrateEstimate(kind) => {
                let estimate = match kind {
                    BweKind::Twcc { estimate, .. } | BweKind::Remb { estimate, .. } => {
                        estimate.as_u64()
                    }
                    _ => return,
                };
                tracing::debug!("egress estimate: {estimate} bit/s");
                self.estimate_bps = Some(estimate);
                self.target_fps = fps_for_estimate(estimate);
                self.quality_dirty = true;
            }
            other => tracing::debug!("rtc event: {other:?}"),
        }
    }
}

/// Frame interval for a target frame rate.
fn interval_for(fps: u32) -> Duration {
    Duration::from_secs_f64(1.0 / f64::from(fps.max(1)))
}

/// Frame rate to send at for a measured capacity.
///
/// Leaves a fifth of the estimate for RTP, RTCP and DTLS overhead, then scales
/// the test track's frame rate. Resolution changes need alternate renditions,
/// which capture will provide.
fn fps_for_estimate(estimate_bps: u64) -> u32 {
    let usable = estimate_bps.saturating_mul(4) / 5;
    let fps = usable
        .saturating_mul(u64::from(MAX_FPS))
        .saturating_add(TEST_STREAM_BITRATE_BPS / 2)
        / TEST_STREAM_BITRATE_BPS;
    u32::try_from(fps)
        .unwrap_or(MAX_FPS)
        .clamp(MIN_FPS, MAX_FPS)
}

async fn sleep_until_opt(at: Option<tokio::time::Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

/// Split an Annex-B H.264 stream into access units, using the AUD NAL that the
/// encoder emits at the start of every frame.
pub fn access_units(stream: &[u8]) -> Vec<Vec<u8>> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 4 < stream.len() {
        let start_len = if stream[i..].starts_with(&[0, 0, 0, 1]) {
            Some(4)
        } else if stream[i..].starts_with(&[0, 0, 1]) {
            Some(3)
        } else {
            None
        };
        match start_len {
            Some(len) if i + len < stream.len() && stream[i + len] & 0x1F == 9 => {
                starts.push(i);
                i += len;
            }
            Some(len) => i += len,
            None => i += 1,
        }
    }

    let mut units = Vec::with_capacity(starts.len());
    for (n, start) in starts.iter().enumerate() {
        let end = starts.get(n + 1).copied().unwrap_or(stream.len());
        units.push(stream[*start..end].to_vec());
    }
    units
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_scales_the_frame_rate() {
        assert_eq!(fps_for_estimate(TEST_STREAM_BITRATE_BPS), 24);
        assert_eq!(fps_for_estimate(10_000_000), 30);
        assert_eq!(fps_for_estimate(150_000), 12);
        assert_eq!(fps_for_estimate(50_000), 5);
        assert_eq!(fps_for_estimate(0), 5);
    }

    #[test]
    fn synthetic_stream_splits_into_frames() {
        let units = access_units(BITSTREAM);
        assert_eq!(units.len(), 60);
        assert!(units.iter().all(|unit| unit.len() > 8));
        assert_eq!(units[0][4] & 0x1F, 9, "each access unit starts with an AUD");
    }
}
