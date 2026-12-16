//! The single HTTP origin: status page, client, `/ws` signaling.
//!
//! Loopback is the host: it gets the status page and may approve, deny or quit.
//! Tailnet peers get the client and are authorized by `whois` alone.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::Query;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::middleware::{self, Next};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::{mpsc, oneshot, watch};
use tracing::{info, warn};

use crate::config::{Config, ServeMode};
use crate::instance::{self, Instance};
use crate::permissions::{self, Permission};
use crate::rtc::{Notice, Session};
use crate::session::{Phase, Request, Sessions};
use crate::tailscale::{Identity, LocalApi, PeerPath};

const CLIENT_HTML: &str = include_str!("../web/client.html");
const CLIENT_JS: &str = include_str!("../web/app.js");
const STATUS_HTML: &str = include_str!("../web/status.html");
const STATUS_JS: &str = include_str!("../web/status.js");
const STYLES: &str = include_str!("../web/styles.css");
/// How long an approved session may reconnect without a new prompt.
const RESUME_GRACE: Duration = Duration::from_secs(15);

/// How serve registration ended.
#[derive(Debug, Clone)]
pub enum ServeState {
    /// `https://<node>/` proxies to this agent.
    Registered,
    /// `tailscaled` refused the write; the operator grant is missing.
    Denied { message: String, command: String },
    /// `serve = "off"` in the configuration.
    Off,
    /// Anything else: tailscaled missing, port conflict, bad answer.
    Failed(String),
}

impl ServeState {
    fn as_json(&self) -> (&'static str, Option<String>, Option<String>) {
        match self {
            Self::Registered => ("registered", None, None),
            Self::Denied { message, command } => {
                ("denied", Some(message.clone()), Some(command.clone()))
            }
            Self::Off => ("off", None, None),
            Self::Failed(message) => ("failed", Some(message.clone()), None),
        }
    }
}

/// Everything the status page and the client learn about the tailnet.
#[derive(Debug, Clone)]
pub struct RuntimeStatus {
    pub dns_name: Option<String>,
    pub tailnet_ips: Vec<IpAddr>,
    pub url: Option<String>,
    pub local_url: String,
    pub serve: ServeState,
    pub qr_svg: Option<String>,
    pub tailnet_version: Option<String>,
    pub permissions: Vec<Permission>,
}

/// Shared application state.
pub struct App {
    pub config: Config,
    pub api: LocalApi,
    pub sessions: Mutex<Sessions>,
    pub state: RwLock<RuntimeStatus>,
    pub port: u16,
    pub started: Instant,
    pub quit: watch::Sender<bool>,
    pub version: String,
}

impl App {
    /// The address to advertise in ICE candidates and reachable URLs: the
    /// first tailnet IPv4, otherwise loopback.
    pub fn advertise_ip(&self) -> IpAddr {
        let state = self.state.read().expect("state lock");
        state
            .tailnet_ips
            .iter()
            .find(|ip| ip.is_ipv4())
            .copied()
            .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))
    }

    /// The first required permission that is missing, if any.
    pub fn blocked_permission(&self) -> Option<String> {
        let state = self.state.read().expect("state lock");
        state
            .permissions
            .iter()
            .find(|permission| !permission.ready && matches!(permission.id, "capture" | "session"))
            .map(|permission| format!("{} is blocked: {}", permission.label, permission.detail))
    }

    fn reachable_url(&self) -> String {
        let state = self.state.read().expect("state lock");
        state
            .url
            .clone()
            .unwrap_or_else(|| format!("http://{}:{}", self.advertise_ip(), self.port))
    }
}

/// Start the agent: bind, register serve, serve both listeners.
pub async fn run(config: Config, api: LocalApi, version: String) -> anyhow::Result<()> {
    let Some(instance) = acquire_instance().await else {
        return Ok(());
    };

    let tailnet = match api.status().await {
        Ok(status) => Some(status),
        Err(error) => {
            warn!("tailscaled status unavailable: {error}");
            None
        }
    };

    let loopback = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, config.port)).await?;
    let port = loopback.local_addr()?.port();

    let mut tailnet_listener = None;
    let permissions = permissions::probe(&api).await;
    let mut state = RuntimeStatus {
        dns_name: tailnet.as_ref().map(|status| status.dns_name.clone()),
        tailnet_ips: tailnet
            .as_ref()
            .map(|status| status.ips.clone())
            .unwrap_or_default(),
        url: None,
        local_url: format!("http://127.0.0.1:{port}"),
        serve: ServeState::Off,
        qr_svg: None,
        tailnet_version: tailnet.as_ref().map(|status| status.version.clone()),
        permissions,
    };

    if let Some(ip) = tailnet
        .as_ref()
        .and_then(|status| status.ips.iter().find(|ip| ip.is_ipv4()))
    {
        match tokio::net::TcpListener::bind(SocketAddr::new(*ip, port)).await {
            Ok(listener) => tailnet_listener = Some(listener),
            Err(error) => warn!("cannot bind tailnet address {ip}:{port}: {error}"),
        }
    }

    let (serve, url) = register_serve(&config, &api, tailnet.as_ref(), port).await;
    state.serve = serve;
    state.url = url.or_else(|| Some(format!("http://{}:{port}", pick_ip(&state.tailnet_ips))));
    state.qr_svg = state.url.as_deref().and_then(qr_svg);

    let (quit, mut quit_rx) = watch::channel(false);
    let app = std::sync::Arc::new(App {
        config,
        api,
        sessions: Mutex::new(Sessions::new()),
        state: RwLock::new(state),
        port,
        started: Instant::now(),
        quit,
        version,
    });

    spawn_permission_probe(app.clone());

    let router = router(app.clone());
    let loopback_service = router
        .clone()
        .into_make_service_with_connect_info::<SocketAddr>();

    if let Some(lock) = &instance {
        lock.set_url(app.state.read().expect("state lock").local_url.clone());
    }

    info!("status page: {}", app.state.read().expect("state lock").local_url);
    info!("client URL: {}", app.reachable_url());
    if let Some(listener) = tailnet_listener {
        info!("also listening on {}", listener.local_addr()?);
        let tailnet_service = router.into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move {
            if let Err(error) = axum::serve(listener, tailnet_service).await {
                warn!("tailnet listener stopped: {error}");
            }
        });
    }

    tokio::select! {
        result = axum::serve(loopback, loopback_service) => result?,
        _ = quit_rx.wait_for(|quit| *quit) => info!("quit requested"),
        result = tokio::signal::ctrl_c() => {
            result?;
            info!("interrupted");
        }
    }

    Ok(())
}

/// Hold the single-instance lock, or open the running instance's page and
/// report that this launch has nothing to do.
async fn acquire_instance() -> Option<Option<Instance>> {
    match instance::acquire().await {
        Ok(instance::Outcome::Existing(url)) => {
            println!("ts-remote is already running: {url}");
            let _ = open::that_detached(&url);
            None
        }
        Ok(instance::Outcome::Primary(lock)) => Some(Some(lock)),
        Err(error) => {
            warn!("single-instance lock unavailable: {error}");
            Some(None)
        }
    }
}

async fn register_serve(
    config: &Config,
    api: &LocalApi,
    tailnet: Option<&crate::tailscale::Status>,
    port: u16,
) -> (ServeState, Option<String>) {
    if config.serve != ServeMode::Auto {
        return (ServeState::Off, None);
    }
    let Some(status) = tailnet else {
        return (ServeState::Failed("tailscaled is not reachable".into()), None);
    };
    match api.register_serve(&status.dns_name, port).await {
        Ok(()) => (
            ServeState::Registered,
            Some(format!("https://{}/", status.dns_name)),
        ),
        Err(error) if error.is_permission_denied() => (
            ServeState::Denied {
                message: error.to_string(),
                command: LocalApi::operator_command(),
            },
            None,
        ),
        Err(error) => {
            warn!("serve registration failed: {error}");
            (ServeState::Failed(error.to_string()), None)
        }
    }
}

fn spawn_permission_probe(app: std::sync::Arc<App>) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(5));
        tick.tick().await;
        loop {
            tick.tick().await;
            let permissions = permissions::probe(&app.api).await;
            app.state.write().expect("state lock").permissions = permissions;
        }
    });
}

fn pick_ip(ips: &[IpAddr]) -> IpAddr {
    ips.iter()
        .find(|ip| ip.is_ipv4())
        .copied()
        .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))
}

fn qr_svg(url: &str) -> Option<String> {
    use qrcode::QrCode;
    let code = QrCode::new(url.as_bytes()).ok()?;
    Some(
        code.render::<qrcode::render::svg::Color>()
            .min_dimensions(180, 180)
            .quiet_zone(true)
            .build(),
    )
}

fn router(app: std::sync::Arc<App>) -> Router {
    Router::new()
        .route("/", get(root))
        .route("/client", get(client_page))
        .route("/app.js", get(app_js))
        .route("/styles.css", get(styles))
        .route("/status.js", get(status_js))
        .route("/api/status", get(status))
        .route("/api/approve", post(approve))
        .route("/api/deny", post(deny))
        .route("/api/end", post(end_session))
        .route("/api/quit", post(quit))
        .route("/ws", get(ws))
        .with_state(app)
        .layer(middleware::from_fn(security_headers))
}

async fn security_headers(request: axum::extract::Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; connect-src 'self' ws: wss:; media-src 'self' blob:; \
             img-src 'self' data:; style-src 'self'; script-src 'self'; \
             frame-ancestors 'none'; base-uri 'none'",
        ),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

async fn root(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    tracing::trace!("root from {addr}");
    if addr.ip().is_loopback() && served_identity(&headers).is_none() {
        Html(STATUS_HTML).into_response()
    } else {
        Html(CLIENT_HTML).into_response()
    }
}

async fn client_page() -> Html<&'static str> {
    Html(CLIENT_HTML)
}

async fn app_js() -> Response {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        CLIENT_JS,
    )
        .into_response()
}

async fn styles() -> Response {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        STYLES,
    )
        .into_response()
}

async fn status_js() -> Response {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        STATUS_JS,
    )
        .into_response()
}

async fn status(State(app): State<std::sync::Arc<App>>) -> Response {
    let state = app.state.read().expect("state lock");
    let (serve_state, serve_message, serve_command) = state.serve.as_json();
    let session = app.sessions.lock().expect("session lock").controller().map(|controller| {
        json!({
            "state": match controller.phase {
                Phase::Pending => "pending",
                Phase::Active => "active",
            },
            "id": controller.id,
            "peer": controller.peer.label(),
            "requested_secs": controller.requested_at.elapsed().as_secs(),
        })
    });
    let body = json!({
        "version": app.version,
        "os": crate::platform::OS,
        "uptime_secs": app.started.elapsed().as_secs(),
        "url": state.url,
        "local_url": state.local_url,
        "qr_svg": state.qr_svg,
        "serve": {
            "state": serve_state,
            "message": serve_message,
            "command": serve_command,
        },
        "permissions": state.permissions,
        "tailnet": state.dns_name.as_ref().map(|dns_name| json!({
            "dns_name": dns_name,
            "ips": state.tailnet_ips,
            "version": state.tailnet_version,
        })),
        "session": session,
    });
    axum::Json(body).into_response()
}

#[derive(Deserialize, Default)]
struct Decision {
    id: Option<u64>,
}

async fn approve(
    State(app): State<std::sync::Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Option<axum::Json<Decision>>,
) -> Response {
    if !host_request(addr, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let requested = body.and_then(|axum::Json(decision)| decision.id);
    let mut sessions = app.sessions.lock().expect("session lock");
    let Some(controller) = sessions.controller() else {
        return StatusCode::CONFLICT.into_response();
    };
    let id = requested.unwrap_or(controller.id);
    if sessions.approve(id) {
        info!("controller {id} approved by the host");
        StatusCode::NO_CONTENT.into_response()
    } else {
        StatusCode::CONFLICT.into_response()
    }
}

async fn deny(
    State(app): State<std::sync::Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Option<axum::Json<Decision>>,
) -> Response {
    if !host_request(addr, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let requested = body.and_then(|axum::Json(decision)| decision.id);
    let mut sessions = app.sessions.lock().expect("session lock");
    let Some(controller) = sessions.controller() else {
        return StatusCode::CONFLICT.into_response();
    };
    let id = requested.unwrap_or(controller.id);
    if sessions.deny(id) {
        info!("controller {id} denied by the host");
        StatusCode::NO_CONTENT.into_response()
    } else {
        StatusCode::CONFLICT.into_response()
    }
}

async fn quit(
    State(app): State<std::sync::Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    if !host_request(addr, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let _ = app.quit.send(true);
    StatusCode::NO_CONTENT.into_response()
}

async fn end_session(
    State(app): State<std::sync::Arc<App>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    if !host_request(addr, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut sessions = app.sessions.lock().expect("session lock");
    let Some(controller) = sessions.controller() else {
        return StatusCode::CONFLICT.into_response();
    };
    let id = controller.id;
    if sessions.finish(id) {
        info!("session {id} ended by the host");
        StatusCode::NO_CONTENT.into_response()
    } else {
        StatusCode::CONFLICT.into_response()
    }
}

#[derive(Deserialize, Default)]
struct WsParams {
    resume: Option<String>,
}

async fn ws(
    upgrade: WebSocketUpgrade,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Query(params): Query<WsParams>,
    headers: HeaderMap,
    State(app): State<std::sync::Arc<App>>,
) -> Response {
    let served = served_identity(&headers);
    let forwarded = forwarded_for(&headers);
    upgrade.on_upgrade(move |socket| {
        handle_ws(socket, addr, served, forwarded, params.resume, app)
    })
}

async fn handle_ws(
    mut socket: WebSocket,
    addr: SocketAddr,
    served: Option<Identity>,
    forwarded: Option<IpAddr>,
    resume: Option<String>,
    app: std::sync::Arc<App>,
) {
    let identity = match identify(&app, addr, served).await {
        Ok(identity) => identity,
        Err(reason) => {
            send(&mut socket, json!({"type": "refused", "reason": reason})).await;
            return;
        }
    };

    if !admitted(&app.config, &identity) {
        let reason = format!("peer {} is not in the allowlist", identity.label());
        info!("refused {reason}");
        send(&mut socket, json!({"type": "refused", "reason": reason})).await;
        return;
    }

    if let Some(reason) = app.blocked_permission() {
        info!("refused session: {reason}");
        send(&mut socket, json!({"type": "permission-blocked", "reason": reason})).await;
        return;
    }

    let auto = (addr.ip().is_loopback() && identity.dns_name == "localhost")
        || app
            .config
            .auto_approve
            .iter()
            .any(|entry| identity.matches(entry));
    let Some((id, token)) =
        establish_controller(&mut socket, &app, &identity, auto, resume).await
    else {
        return;
    };

    send(
        &mut socket,
        json!({"type": "approved", "id": id, "token": token}),
    )
    .await;

    let bind = if identity.dns_name == "localhost" {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    } else {
        app.advertise_ip()
    };
    drive_session(&mut socket, &app, &identity, id, bind, forwarded).await;

    let mut sessions = app.sessions.lock().expect("session lock");
    let still_active = sessions
        .controller()
        .is_some_and(|controller| controller.id == id && controller.phase == Phase::Active);
    if still_active && sessions.detach(id, RESUME_GRACE, Instant::now()) {
        info!("controller {id} detached; resumable for {}s", RESUME_GRACE.as_secs());
    } else if sessions.finish(id) {
        info!("controller {id} ended");
    }
}

/// Resume an approved session or ask the host for a new one.
async fn establish_controller(
    socket: &mut WebSocket,
    app: &std::sync::Arc<App>,
    identity: &Identity,
    auto: bool,
    resume: Option<String>,
) -> Option<(u64, String)> {
    if let Some(token) = resume {
        let resumed = app
            .sessions
            .lock()
            .expect("session lock")
            .resume(&token, identity);
        if let Some(id) = resumed {
            info!("controller {id} resumed without a prompt");
            return Some((id, token));
        }
        send(socket, json!({"type": "ended", "reason": "the session ended"})).await;
        return None;
    }

    let timeout = Duration::from_secs(app.config.approval_timeout_secs);
    let request = {
        let mut sessions = app.sessions.lock().expect("session lock");
        sessions.request(identity, auto, timeout, Instant::now())
    };

    match request {
        Request::Approved { id, token } => Some((id, token)),
        Request::Busy { peer } => {
            send(
                socket,
                json!({"type": "busy", "reason": format!("{peer} is controlling this machine")}),
            )
            .await;
            None
        }
        Request::Pending { id, deadline } => {
            info!("{} is waiting for approval", identity.label());
            send(socket, json!({"type": "pending", "id": id})).await;
            match await_verdict(socket, app, id, deadline).await {
                Verdict::Approved => {
                    let token = app
                        .sessions
                        .lock()
                        .expect("session lock")
                        .controller()
                        .filter(|controller| controller.id == id)
                        .map(|controller| controller.token.clone())
                        .unwrap_or_default();
                    Some((id, token))
                }
                Verdict::Denied(reason) => {
                    send(socket, json!({"type": "refused", "reason": reason})).await;
                    app.sessions.lock().expect("session lock").finish(id);
                    None
                }
                Verdict::Gone => {
                    app.sessions.lock().expect("session lock").finish(id);
                    None
                }
            }
        }
    }
}

enum Verdict {
    Approved,
    Denied(String),
    Gone,
}

async fn await_verdict(
    socket: &mut WebSocket,
    app: &std::sync::Arc<App>,
    id: u64,
    deadline: Instant,
) -> Verdict {
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        tokio::select! {
            message = socket.recv() => {
                match message {
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return Verdict::Gone,
                    Some(Ok(_)) => {}
                }
            }
            () = tokio::time::sleep(remaining.min(Duration::from_millis(250))) => {
                let mut sessions = app.sessions.lock().expect("session lock");
                if sessions.is_active(id) {
                    return Verdict::Approved;
                }
                if sessions.expire(Instant::now()) {
                    return Verdict::Denied("approval timed out".into());
                }
                if sessions.controller().is_none() {
                    return Verdict::Denied("the host denied control".into());
                }
            }
        }
    }
}

async fn drive_session(
    socket: &mut WebSocket,
    app: &std::sync::Arc<App>,
    identity: &Identity,
    id: u64,
    advertise: IpAddr,
    forwarded: Option<IpAddr>,
) {
    let Some(offer) = wait_for_offer(socket).await else {
        return;
    };

    let (session, answer) = match Session::accept(offer, advertise).await {
        Ok(pair) => pair,
        Err(error) => {
            warn!("cannot accept offer: {error}");
            send(socket, json!({"type": "refused", "reason": format!("negotiation failed: {error}")}))
                .await;
            return;
        }
    };
    tracing::debug!("answer candidates: {}", answer.matches("a=candidate").count());
    let answer: serde_json::Value =
        serde_json::from_str(&answer).unwrap_or(serde_json::Value::Null);
    send(socket, json!({"type": "answer", "sdp": answer})).await;

    let (cancel_tx, cancel_rx) = oneshot::channel();
    let (notice_tx, mut notice_rx) = mpsc::unbounded_channel();
    let (candidate_tx, candidate_rx) = mpsc::unbounded_channel();
    tokio::spawn(session.run(cancel_rx, candidate_rx, notice_tx));

    loop {
        tokio::select! {
            message = socket.recv() => {
                match message {
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    Some(Ok(Message::Text(text))) => {
                        tracing::debug!("ws message: {}", truncate(&text, 120));
                        if let Some(line) = trickled_candidate(&text) {
                            let _ = candidate_tx.send(line);
                        }
                    }
                    Some(Ok(_)) => {}
                }
            }
            Some(notice) = notice_rx.recv() => {
                match notice {
                    Notice::Connected => {
                        let path = report_path(app, identity, forwarded).await;
                        send(socket, path).await;
                    }
                    Notice::Quality(quality) => {
                        send(
                            socket,
                            json!({
                                "type": "quality",
                                "fps": quality.target_fps,
                                "estimate_bps": quality.estimate_bps,
                                "dropped": quality.dropped,
                            }),
                        )
                        .await;
                    }
                    Notice::Closed(reason) => {
                        send(socket, json!({"type": "ended", "reason": reason})).await;
                        break;
                    }
                }
            }
            () = tokio::time::sleep(Duration::from_secs(1)) => {
                let active = app.sessions.lock().expect("session lock").is_active(id);
                if !active {
                    send(
                        socket,
                        json!({"type": "ended", "reason": "the host ended the session"}),
                    )
                    .await;
                    break;
                }
            }
            else => break,
        }
    }

    let _ = cancel_tx.send(());
}

async fn wait_for_offer(socket: &mut WebSocket) -> Option<str0m::change::SdpOffer> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            send(socket, json!({"type": "refused", "reason": "no offer arrived"})).await;
            return None;
        }
        tokio::select! {
            message = socket.recv() => {
                match message {
                    Some(Ok(Message::Text(text))) => {
                        tracing::debug!("signaling message: {}", truncate(&text, 200));
                        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
                            continue;
                        };
                        if value.get("type").and_then(|kind| kind.as_str()) != Some("offer") {
                            continue;
                        }
                        let Some(sdp) = value.get("sdp") else {
                            continue;
                        };
                        let parsed = serde_json::from_value(sdp.clone()).ok();
                        if let Some(value) = sdp.as_str() {
                            tracing::debug!("offer candidates: {}", value.matches("a=candidate").count());
                        }
                        return parsed;
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return None,
                    Some(Ok(_)) => {}
                }
            }
            () = tokio::time::sleep(remaining) => {
                send(socket, json!({"type": "refused", "reason": "no offer arrived"})).await;
                return None;
            }
        }
    }
}

async fn report_path(
    app: &App,
    identity: &Identity,
    forwarded: Option<IpAddr>,
) -> serde_json::Value {
    if identity.dns_name == "localhost" {
        return json!({"type": "path", "path": "direct", "relay": null});
    }
    if let Some(ip) = forwarded
        && let Ok(resolved) = app.api.whois(SocketAddr::new(ip, 0)).await
        && let Ok(status) = app.api.status().await
    {
        if resolved.dns_name == status.dns_name {
            return json!({"type": "path", "path": "direct", "relay": null});
        }
        if let Some(peer) = status.peer_for(&resolved) {
            return path_json(peer);
        }
    }
    match app.api.status().await {
        Ok(status) => match status.peer_for(identity) {
            Some(peer) => path_json(peer),
            None => json!({"type": "path", "path": "unknown", "relay": null}),
        },
        Err(error) => {
            warn!("cannot read tailnet status for path: {error}");
            json!({"type": "path", "path": "unknown", "relay": null})
        }
    }
}

fn path_json(peer: &crate::tailscale::Peer) -> serde_json::Value {
    match peer.path() {
        PeerPath::Direct => json!({"type": "path", "path": "direct", "relay": null}),
        PeerPath::Relayed => json!({"type": "path", "path": "relayed", "relay": peer.relay}),
        PeerPath::Offline => json!({"type": "path", "path": "offline", "relay": null}),
    }
}



async fn identify(
    app: &App,
    addr: SocketAddr,
    served: Option<Identity>,
) -> Result<Identity, String> {
    if let Some(identity) = served {
        return Ok(identity);
    }
    if addr.ip().is_loopback() {
        return Ok(Identity::local());
    }
    app.api
        .whois(addr)
        .await
        .map_err(|error| format!("authorization unavailable: {error}"))
}

/// Identity headers that `tailscaled` serve adds to proxied requests. They are
/// trusted only when the connection itself came from loopback.
fn served_identity(headers: &HeaderMap) -> Option<Identity> {
    let login = header_str(headers, "tailscale-user-login")?;
    let display = header_str(headers, "tailscale-user-name");
    Some(Identity {
        login: Some(login.clone()),
        display,
        node: login.clone(),
        dns_name: String::new(),
        tags: Vec::new(),
    })
}

fn forwarded_for(headers: &HeaderMap) -> Option<IpAddr> {
    header_str(headers, "x-forwarded-for")?
        .split(',')
        .next()?
        .trim()
        .parse()
        .ok()
}

fn header_str(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

fn host_request(addr: SocketAddr, headers: &HeaderMap) -> bool {
    addr.ip().is_loopback() && served_identity(headers).is_none()
}

fn admitted(config: &Config, identity: &Identity) -> bool {
    if identity.dns_name == "localhost" {
        return true;
    }
    if config.allow.is_empty() {
        identity.is_user_device()
    } else {
        config.allow.iter().any(|entry| identity.matches(entry))
    }
}

fn trickled_candidate(text: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    if value.get("type").and_then(|kind| kind.as_str()) != Some("candidate") {
        return None;
    }
    value.get("candidate").and_then(|line| line.as_str()).map(str::to_string)
}

fn truncate(text: &str, max: usize) -> &str {
    match text.char_indices().nth(max) {
        Some((index, _)) => &text[..index],
        None => text,
    }
}

async fn send(socket: &mut WebSocket, value: serde_json::Value) {
    let text = value.to_string();
    let _ = socket.send(Message::Text(text.into())).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn test_app(api: LocalApi) -> std::sync::Arc<App> {
        let (quit, _) = watch::channel(false);
        std::sync::Arc::new(App {
            config: Config::default(),
            api,
            sessions: Mutex::new(Sessions::new()),
            state: RwLock::new(RuntimeStatus {
                dns_name: None,
                tailnet_ips: Vec::new(),
                url: None,
                local_url: "http://127.0.0.1:0".into(),
                serve: ServeState::Off,
                qr_svg: None,
                tailnet_version: None,
                permissions: Vec::new(),
            }),
            port: 0,
            started: Instant::now(),
            quit,
            version: "test".into(),
        })
    }

    fn user(login: &str) -> Identity {
        Identity {
            login: Some(login.into()),
            display: None,
            node: "node".into(),
            dns_name: "node.example.ts.net".into(),
            tags: Vec::new(),
        }
    }

    fn tagged() -> Identity {
        Identity {
            login: Some("tagged-devices".into()),
            display: None,
            node: "svc".into(),
            dns_name: "svc.example.ts.net".into(),
            tags: vec!["tag:svc".into()],
        }
    }

    #[test]
    fn default_policy_admits_user_devices_only() {
        let config = Config::default();
        assert!(admitted(&config, &user("a@example")));
        assert!(!admitted(&config, &tagged()));
        assert!(admitted(&config, &Identity::local()));
    }

    #[test]
    fn allowlist_admits_login_or_tag() {
        let config = Config {
            allow: vec!["tag:svc".into()],
            ..Config::default()
        };
        assert!(admitted(&config, &tagged()));
        assert!(!admitted(&config, &user("a@example")));
    }

    #[test]
    fn forwarded_for_takes_the_first_hop() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", "100.64.0.2, 10.0.0.1".parse().unwrap());
        assert_eq!(
            forwarded_for(&headers),
            Some("100.64.0.2".parse().unwrap())
        );
        assert_eq!(forwarded_for(&HeaderMap::new()), None);
    }

    #[tokio::test]
    async fn unresolvable_identity_reports_authorization_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("localapi.sock");
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buf = [0_u8; 2048];
            let _ = stream.read(&mut buf).await;
            let _ = stream
                .write_all(
                    b"HTTP/1.1 404 Not Found
Content-Length: 9

no match
",
                )
                .await;
        });

        let app = test_app(LocalApi::with_socket(socket));
        let addr: SocketAddr = "203.0.113.7:5555".parse().unwrap();
        let error = identify(&app, addr, None).await.unwrap_err();
        assert!(error.contains("authorization unavailable"), "{error}");
    }
}
