//! Minimal client for the system `tailscaled` `LocalAPI`.
//!
//! The agent uses two endpoints: `whois` to turn a connection's source address
//! into a tailnet identity, and `serve-config` to publish itself at
//! `https://<node>.<tailnet>.ts.net/` without the user running a command.
//! No accounts or secrets live here; the tailnet is the authority.

use std::collections::HashMap;
use std::fmt;
use std::net::IpAddr;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

/// Environment override, used by tests and by Flatpak builds.
pub const SOCKET_ENV: &str = "TS_REMOTE_LOCALAPI";

const DEFAULT_SOCKET: &str = "/var/run/tailscale/tailscaled.sock";

/// A `LocalAPI` failure.
#[derive(Debug)]
pub enum ApiError {
    /// The socket could not be reached or the exchange failed.
    Io(std::io::Error),
    /// The response could not be parsed.
    Protocol(String),
    /// `tailscaled` rejected the caller as not being the operator.
    PermissionDenied(String),
    /// A non-success HTTP status.
    Http { status: u16, body: String },
    /// The body was not the expected JSON.
    Json(String),
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "localapi: {error}"),
            Self::Protocol(message) | Self::PermissionDenied(message) | Self::Json(message) => {
                write!(f, "localapi: {message}")
            }
            Self::Http { status, body } => write!(f, "localapi: HTTP {status}: {body}"),
        }
    }
}

impl std::error::Error for ApiError {}

impl From<std::io::Error> for ApiError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// Why a peer cannot be identified.
impl ApiError {
    /// Whether the failure is the missing operator grant.
    pub fn is_permission_denied(&self) -> bool {
        matches!(self, Self::PermissionDenied(_))
    }
}

/// A tailnet peer as reported by `whois`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    /// Login of the owning user, e.g. `name@github`. Absent on tagged nodes.
    pub login: Option<String>,
    /// Display name of the owning user.
    pub display: Option<String>,
    /// Short node name.
    pub node: String,
    /// Fully qualified DNS name without the trailing dot.
    pub dns_name: String,
    /// Node tags, e.g. `tag:devices`.
    pub tags: Vec<String>,
}

impl Identity {
    /// The identity of a connection that came from the host itself.
    pub fn local() -> Self {
        Self {
            login: None,
            display: Some("this host".into()),
            node: "localhost".into(),
            dns_name: "localhost".into(),
            tags: Vec::new(),
        }
    }

    /// Whether this is a tagged node rather than a user device.
    pub fn is_tagged(&self) -> bool {
        !self.tags.is_empty()
    }

    /// How the peer is named in messages and on the status page.
    pub fn label(&self) -> String {
        match (&self.login, self.is_tagged()) {
            (Some(login), _) if !self.is_tagged() => {
                format!("{login} ({})", self.node)
            }
            (_, true) => format!("{} [{}]", self.node, self.tags.join(", ")),
            _ => self.node.clone(),
        }
    }

    /// Whether the identity matches one allowlist entry, which may be a login
    /// or a tag.
    pub fn matches(&self, entry: &str) -> bool {
        self.login.as_deref() == Some(entry) || self.tags.iter().any(|tag| tag == entry)
    }

    /// The default policy: any user device on the tailnet, but not a tagged
    /// node and not an unidentified connection.
    pub fn is_user_device(&self) -> bool {
        self.login.is_some() && !self.is_tagged()
    }
}

/// A tailnet peer from the status document.
#[derive(Debug, Clone)]
pub struct Peer {
    pub dns_name: String,
    pub name: String,
    pub online: bool,
    /// A selected direct path, empty when traffic is relayed.
    pub cur_addr: String,
    /// Relay region when no direct path is selected.
    pub relay: String,
    pub login: Option<String>,
    pub tags: Vec<String>,
}

/// The path a peer's traffic takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerPath {
    Direct,
    Relayed,
    Offline,
}

impl Peer {
    /// Classify the peer's current path the same way `tailscale status` does.
    pub fn path(&self) -> PeerPath {
        if !self.online {
            PeerPath::Offline
        } else if self.cur_addr.is_empty() {
            PeerPath::Relayed
        } else {
            PeerPath::Direct
        }
    }
}

/// A snapshot of the tailnet needed by the agent.
#[derive(Debug, Clone)]
pub struct Status {
    /// This node's DNS name without the trailing dot.
    pub dns_name: String,
    pub ips: Vec<IpAddr>,
    pub version: String,
    pub magic_dns_suffix: String,
    pub backend_state: String,
    pub peers: Vec<Peer>,
}

impl Status {
    /// Find the peer behind a `whois` identity.
    pub fn peer_for(&self, identity: &Identity) -> Option<&Peer> {
        self.peers
            .iter()
            .find(|peer| peer.dns_name.trim_end_matches('.') == identity.dns_name)
    }
}

/// The `LocalAPI` client.
#[derive(Debug, Clone)]
pub struct LocalApi {
    socket: PathBuf,
}

impl Default for LocalApi {
    fn default() -> Self {
        Self::new()
    }
}

impl LocalApi {
    /// Connect through `$TS_REMOTE_LOCALAPI` or the platform default.
    pub fn new() -> Self {
        let socket = std::env::var_os(SOCKET_ENV)
            .map_or_else(|| PathBuf::from(DEFAULT_SOCKET), PathBuf::from);
        Self { socket }
    }

    /// Use a specific socket path.
    pub fn with_socket(socket: impl Into<PathBuf>) -> Self {
        Self {
            socket: socket.into(),
        }
    }

    /// The socket this client talks to.
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// The command that grants serve permission on this host.
    pub fn operator_command() -> String {
        let user = std::env::var("USER").unwrap_or_else(|_| "$USER".into());
        format!("sudo tailscale set --operator={user}")
    }

    /// Resolve a connection's source address to a tailnet identity.
    pub async fn whois(&self, addr: std::net::SocketAddr) -> Result<Identity, ApiError> {
        let path = format!("/localapi/v0/whois?addr={addr}");
        let raw: RawWhois = self.get_json(&path).await?;
        let (login, display) = match raw.user_profile {
            Some(profile) => (profile.login_name, profile.display_name),
            None => (None, None),
        };
        let dns_name = if raw.node.name.is_empty() {
            raw.node.dns_name.trim_end_matches('.')
        } else {
            raw.node.name.trim_end_matches('.')
        };
        Ok(Identity {
            login,
            display,
            node: if raw.node.computed_name.is_empty() {
                raw.node.host_name
            } else {
                raw.node.computed_name
            },
            dns_name: dns_name.to_string(),
            tags: raw.node.tags,
        })
    }

    /// Read the tailnet status document.
    pub async fn status(&self) -> Result<Status, ApiError> {
        let raw: RawStatus = self.get_json("/localapi/v0/status").await?;
        let mut peers = Vec::with_capacity(raw.peer.len());
        for node in raw.peer.into_values() {
            peers.push(Peer {
                dns_name: node.dns_name.trim_end_matches('.').to_string(),
                name: if node.computed_name.is_empty() {
                    node.host_name
                } else {
                    node.computed_name
                },
                online: node.online,
                cur_addr: node.cur_addr,
                relay: node.relay,
                login: raw
                    .user
                    .get(&node.user_id.to_string())
                    .and_then(|user| user.login_name.clone()),
                tags: node.tags,
            });
        }
        Ok(Status {
            dns_name: raw.me.dns_name.trim_end_matches('.').to_string(),
            ips: raw.tailscale_ips,
            version: raw.version,
            magic_dns_suffix: raw.magic_dns_suffix,
            backend_state: raw.backend_state,
            peers,
        })
    }

    /// Register `http://127.0.0.1:<port>` at `https://<dns_name>/`, preserving
    /// every other serve entry.
    pub async fn register_serve(&self, dns_name: &str, port: u16) -> Result<(), ApiError> {
        let mut config = self.serve_config().await?;
        let object = config
            .as_object_mut()
            .ok_or_else(|| ApiError::Protocol("serve config is not an object".into()))?;

        let tcp = object
            .entry("TCP")
            .or_insert_with(|| serde_json::json!({}))
            .as_object_mut()
            .ok_or_else(|| ApiError::Protocol("serve TCP is not an object".into()))?;
        match tcp.get("443") {
            Some(existing) if existing.get("HTTPS") != Some(&serde_json::Value::Bool(true)) => {
                return Err(ApiError::Http {
                    status: 409,
                    body: "port 443 is already served by a non-HTTPS config".into(),
                });
            }
            _ => {
                tcp.insert("443".into(), serde_json::json!({ "HTTPS": true }));
            }
        }

        let web = object
            .entry("Web")
            .or_insert_with(|| serde_json::json!({}))
            .as_object_mut()
            .ok_or_else(|| ApiError::Protocol("serve Web is not an object".into()))?;
        let host = web
            .entry(format!("{dns_name}:443"))
            .or_insert_with(|| serde_json::json!({ "Handlers": {} }))
            .as_object_mut()
            .ok_or_else(|| ApiError::Protocol("serve host entry is not an object".into()))?;
        host.entry("Handlers")
            .or_insert_with(|| serde_json::json!({}))
            .as_object_mut()
            .ok_or_else(|| ApiError::Protocol("serve handlers are not an object".into()))?
            .insert(
                "/".into(),
                serde_json::json!({ "Proxy": format!("http://127.0.0.1:{port}") }),
            );

        self.set_serve_config(&config).await
    }

    /// Read the serve config document.
    pub async fn serve_config(&self) -> Result<serde_json::Value, ApiError> {
        self.get_json("/localapi/v0/serve-config").await
    }

    /// Replace the serve config document.
    pub async fn set_serve_config(&self, config: &serde_json::Value) -> Result<(), ApiError> {
        let body = serde_json::to_vec(config).map_err(|error| ApiError::Json(error.to_string()))?;
        self.send("/localapi/v0/serve-config", Some(&body)).await?;
        Ok(())
    }

    async fn get_json<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        let body = self.send(path, None).await?;
        serde_json::from_slice(&body).map_err(|error| ApiError::Json(error.to_string()))
    }

    async fn send(&self, path: &str, body: Option<&[u8]>) -> Result<Vec<u8>, ApiError> {
        let mut stream = UnixStream::connect(&self.socket).await?;
        let method = if body.is_some() { "POST" } else { "GET" };
        let mut request = format!(
            "{method} {path} HTTP/1.1\r\nHost: local-tailscaled.sock\r\nConnection: close\r\n"
        );
        if let Some(body) = body {
            request.push_str("Content-Type: application/json\r\n");
            request.push_str("Content-Length: ");
            request.push_str(&body.len().to_string());
            request.push_str("\r\n");
        }
        request.push_str("\r\n");
        stream.write_all(request.as_bytes()).await?;
        if let Some(body) = body {
            stream.write_all(body).await?;
        }
        stream.flush().await?;

        let mut response = Vec::new();
        stream.read_to_end(&mut response).await?;
        parse_response(&response)
    }
}

fn parse_response(response: &[u8]) -> Result<Vec<u8>, ApiError> {
    let split = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| ApiError::Protocol("response has no header terminator".into()))?;
    let head = String::from_utf8_lossy(&response[..split]);
    let mut lines = head.lines();
    let status_line = lines
        .next()
        .ok_or_else(|| ApiError::Protocol("response has no status line".into()))?;
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| ApiError::Protocol(format!("bad status line {status_line:?}")))?;

    let mut chunked = false;
    for line in lines {
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("transfer-encoding")
            && value.trim().eq_ignore_ascii_case("chunked")
        {
            chunked = true;
        }
    }

    let raw_body = &response[split + 4..];
    let body = if chunked {
        dechunk(raw_body)?
    } else {
        raw_body.to_vec()
    };

    if status == 403 {
        return Err(ApiError::PermissionDenied(
            String::from_utf8_lossy(&body).trim().to_string(),
        ));
    }
    if !(200..300).contains(&status) {
        return Err(ApiError::Http {
            status,
            body: String::from_utf8_lossy(&body).trim().to_string(),
        });
    }
    Ok(body)
}

fn dechunk(mut body: &[u8]) -> Result<Vec<u8>, ApiError> {
    let mut out = Vec::new();
    loop {
        let line_end = body
            .windows(2)
            .position(|window| window == b"\r\n")
            .ok_or_else(|| ApiError::Protocol("chunked body has no size line".into()))?;
        let size_text = std::str::from_utf8(&body[..line_end])
            .map_err(|error| ApiError::Protocol(error.to_string()))?;
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| ApiError::Protocol(format!("bad chunk size {size_text:?}")))?;
        body = &body[line_end + 2..];
        if size == 0 {
            return Ok(out);
        }
        if body.len() < size {
            return Err(ApiError::Protocol("truncated chunk".into()));
        }
        out.extend_from_slice(&body[..size]);
        body = body.get(size + 2..).unwrap_or_default();
    }
}

#[derive(Deserialize)]
struct RawWhois {
    #[serde(rename = "Node")]
    node: RawNode,
    #[serde(rename = "UserProfile")]
    user_profile: Option<RawUser>,
}

#[derive(Deserialize, Default)]
struct RawStatus {
    #[serde(rename = "Self")]
    me: RawNode,
    #[serde(rename = "TailscaleIPs", default)]
    tailscale_ips: Vec<IpAddr>,
    #[serde(rename = "Version", default)]
    version: String,
    #[serde(rename = "MagicDNSSuffix", default)]
    magic_dns_suffix: String,
    #[serde(rename = "BackendState", default)]
    backend_state: String,
    #[serde(rename = "Peer", default)]
    peer: HashMap<String, RawNode>,
    #[serde(rename = "User", default)]
    user: HashMap<String, RawUser>,
}

#[derive(Deserialize, Default)]
struct RawNode {
    #[serde(rename = "DNSName", default)]
    dns_name: String,
    /// `whois` reports the FQDN as `Name`; `status` uses `DNSName`.
    #[serde(rename = "Name", default)]
    name: String,
    #[serde(rename = "ComputedName", default)]
    computed_name: String,
    #[serde(rename = "HostName", default)]
    host_name: String,
    #[serde(rename = "Tags", default)]
    tags: Vec<String>,
    #[serde(rename = "CurAddr", default)]
    cur_addr: String,
    #[serde(rename = "Relay", default)]
    relay: String,
    #[serde(rename = "Online", default)]
    online: bool,
    #[serde(rename = "UserID", default)]
    user_id: i64,
}

#[derive(Deserialize, Default, Clone)]
struct RawUser {
    #[serde(rename = "LoginName", default)]
    login_name: Option<String>,
    #[serde(rename = "DisplayName", default)]
    display_name: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_chunked_responses() {
        let response = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n7\r\n{\"a\":1}\r\n0\r\n\r\n";
        let body = parse_response(response).unwrap();
        assert_eq!(body, b"{\"a\":1}");
    }

    #[test]
    fn recognises_permission_denied() {
        let response = b"HTTP/1.1 403 Forbidden\r\nContent-Length: 10\r\n\r\nAccess den";
        let error = parse_response(response).unwrap_err();
        assert!(error.is_permission_denied());
    }

    #[test]
    fn allowlist_matches_logins_and_tags() {
        let user = Identity {
            login: Some("a@example".into()),
            display: None,
            node: "n".into(),
            dns_name: "n.example.ts.net".into(),
            tags: Vec::new(),
        };
        assert!(user.matches("a@example"));
        assert!(!user.matches("tag:devices"));
        assert!(user.is_user_device());

        let tagged = Identity {
            login: Some("tagged-devices".into()),
            display: None,
            node: "t".into(),
            dns_name: "t.example.ts.net".into(),
            tags: vec!["tag:devices".into()],
        };
        assert!(tagged.matches("tag:devices"));
        assert!(!tagged.is_user_device());
        assert_eq!(tagged.label(), "t [tag:devices]");
    }

    #[test]
    fn peer_path_matches_tailscale_semantics() {
        let mut peer = Peer {
            dns_name: "p".into(),
            name: "p".into(),
            online: true,
            cur_addr: "100.64.0.2:41641".into(),
            relay: "den".into(),
            login: None,
            tags: Vec::new(),
        };
        assert_eq!(peer.path(), PeerPath::Direct);
        peer.cur_addr.clear();
        assert_eq!(peer.path(), PeerPath::Relayed);
        peer.online = false;
        assert_eq!(peer.path(), PeerPath::Offline);
    }
}
