//! Spike (task 1.3): str0m H.264 end-to-end to a browser.
//!
//! Serves a throwaway page that opens a WebSocket, exchanges one SDP offer and
//! answer, and receives a video track made of synthetic H.264 access units.
//! The bitstream is a two-second 640x360 testsrc2 clip encoded with x264
//! (baseline, AUD per access unit) and looped.
//!
//! Run with `cargo run --example webrtc_spike`, open the printed URL, and
//! expect the test pattern to play.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Html;
use axum::routing::get;
use str0m::change::SdpOffer;
use str0m::format::Codec;
use str0m::media::{Frequency, MediaKind, MediaTime, Mid, Pt};
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc, RtcError};
use tokio::net::UdpSocket;

const PAGE: &str = include_str!("spike/index.html");
const BITSTREAM: &[u8] = include_bytes!("../assets/synthetic.h264");

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "webrtc_spike=info,str0m=info".into()),
        )
        .init();

    str0m::crypto::from_feature_flags().install_process_default();

    let app = Router::new()
        .route("/", get(|| async { Html(PAGE) }))
        .route("/ws", get(ws_handler));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    println!("spike listening on http://{addr}");

    axum::serve(listener, app).await?;
    Ok(())
}

async fn ws_handler(upgrade: WebSocketUpgrade) -> impl axum::response::IntoResponse {
    upgrade.on_upgrade(handle_socket)
}

async fn handle_socket(mut ws: WebSocket) {
    let offer = match ws.recv().await {
        Some(Ok(Message::Text(text))) => match serde_json::from_str::<SdpOffer>(&text) {
            Ok(offer) => offer,
            Err(error) => {
                eprintln!("bad offer: {error}");
                return;
            }
        },
        other => {
            eprintln!("expected an SDP offer, got {other:?}");
            return;
        }
    };

    let socket = match UdpSocket::bind("127.0.0.1:0").await {
        Ok(socket) => socket,
        Err(error) => {
            eprintln!("udp bind failed: {error}");
            return;
        }
    };
    let udp_addr = match socket.local_addr() {
        Ok(addr) => addr,
        Err(error) => {
            eprintln!("udp addr failed: {error}");
            return;
        }
    };

    let mut rtc = Rtc::builder().build(Instant::now());
    let candidate = Candidate::host(udp_addr, "udp").expect("loopback host candidate");
    rtc.add_local_candidate(candidate.clone());

    let answer = match rtc.sdp_api().accept_offer(offer) {
        Ok(answer) => answer,
        Err(error) => {
            eprintln!("accept_offer failed: {error}");
            return;
        }
    };
    let answer = serde_json::to_string(&answer).expect("answer serializes");
    if ws.send(Message::Text(answer.into())).await.is_err() {
        return;
    }

    let session = tokio::spawn(run(rtc, socket, udp_addr));

    // Keep signaling open so the browser does not treat the call as over.
    while let Some(Ok(message)) = ws.recv().await {
        if matches!(message, Message::Close(_)) {
            break;
        }
    }
    session.abort();
}

struct Session {
    rtc: Rtc,
    socket: UdpSocket,
    local_addr: SocketAddr,
    timeout: Option<Instant>,
    mid: Option<Mid>,
    pt: Option<Pt>,
    connected: bool,
}

async fn run(rtc: Rtc, socket: UdpSocket, local_addr: SocketAddr) {
    let frames = access_units(BITSTREAM);
    if frames.is_empty() {
        eprintln!("no access units in the synthetic bitstream");
        return;
    }

    let mut session = Session {
        rtc,
        socket,
        local_addr,
        timeout: None,
        mid: None,
        pt: None,
        connected: false,
    };

    if let Err(error) = session.drive().await {
        eprintln!("session failed: {error}");
        return;
    }

    let start = Instant::now();
    let mut next_frame = start + Duration::from_millis(33);
    let mut index = 0_usize;
    let mut buf = vec![0_u8; 2048];

    loop {
        let timeout_at = session.timeout.map(tokio::time::Instant::from_std);

        tokio::select! {
            result = session.socket.recv_from(&mut buf) => {
                match result {
                    Ok((len, source)) => {
                        let now = Instant::now();
                        match Receive::new(Protocol::Udp, source, session.local_addr, &buf[..len]) {
                            Ok(receive) => {
                                if let Err(error) = session.rtc.handle_input(Input::Receive(now, receive)) {
                                    eprintln!("rtc input failed: {error}");
                                    return;
                                }
                            }
                            Err(error) => eprintln!("undecodable datagram: {error}"),
                        }
                    }
                    Err(error) => {
                        eprintln!("udp receive failed: {error}");
                        return;
                    }
                }
            }
            () = sleep_until_opt(timeout_at), if timeout_at.is_some() => {
                if let Err(error) = session.rtc.handle_input(Input::Timeout(Instant::now())) {
                    eprintln!("rtc timeout failed: {error}");
                    return;
                }
            }
            () = tokio::time::sleep_until(tokio::time::Instant::from_std(next_frame)),
                if session.connected && session.mid.is_some() && session.pt.is_some() =>
            {
                next_frame += Duration::from_millis(33);
                let wallclock = Instant::now();
                let (Some(mid), Some(pt)) = (session.mid, session.pt) else {
                    continue;
                };
                let media_time = MediaTime::new(index as u64 * 3_000, Frequency::NINETY_KHZ);
                let frame = &frames[index % frames.len()];
                let result = session
                    .rtc
                    .writer(mid)
                    .expect("media exists")
                    .write(pt, wallclock, media_time, frame.clone());
                if let Err(error) = result {
                    eprintln!("media write failed: {error}");
                    return;
                }
                index += 1;
            }
        }

        if let Err(error) = session.drive().await {
            eprintln!("session failed: {error}");
            return;
        }
    }
}

async fn sleep_until_opt(at: Option<tokio::time::Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

impl Session {
    /// Drain every queued output. This must run to `Output::Timeout` after
    /// every mutation of the `Rtc`.
    async fn drive(&mut self) -> Result<(), RtcError> {
        loop {
            match self.rtc.poll_output()? {
                Output::Timeout(at) => {
                    self.timeout = Some(at);
                    return Ok(());
                }
                Output::Transmit(transmit) => {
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
                self.mid = Some(added.mid);
                self.pt = self
                    .rtc
                    .codec_config()
                    .params()
                    .iter()
                    .find(|params| params.spec().codec == Codec::H264)
                    .map(str0m::format::PayloadParams::pt);
                tracing::info!("video media added: mid {:?} pt {:?}", self.mid, self.pt);
            }
            Event::IceConnectionStateChange(state) => {
                tracing::info!("ice state: {state:?}");
                if state == IceConnectionState::Connected {
                    self.connected = true;
                }
            }
            Event::Connected => tracing::info!("connected"),
            Event::KeyframeRequest(request) => {
                tracing::info!("keyframe request: {request:?}");
            }
            other => tracing::debug!("event: {other:?}"),
        }
    }
}

/// Split an Annex-B H.264 stream into access units, using the AUD NAL that the
/// encoder emits at the start of every frame.
fn access_units(stream: &[u8]) -> Vec<Vec<u8>> {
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
    fn synthetic_stream_splits_into_frames() {
        let units = access_units(BITSTREAM);
        assert_eq!(units.len(), 60);
        assert!(units.iter().all(|unit| unit.len() > 8));
        assert_eq!(
            units[0][4] & 0x1F,
            9,
            "each access unit starts with an AUD"
        );
    }
}
