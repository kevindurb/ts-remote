//! Platform permission probing for the setup and status pages.
//!
//! Each entry says whether the agent can capture and control, why not when it
//! cannot, and in terms of the operating-system prompt the user will see. The
//! probe is live: it runs again every few seconds, so a permission granted in
//! system settings or a desktop session that appears later clears the block
//! without reinstalling anything.

use std::path::Path;

#[cfg(unix)]
use std::os::unix::fs::FileTypeExt;

use serde::Serialize;

use crate::tailscale::LocalApi;

/// One capability the agent needs, as shown on the status page.
#[derive(Debug, Clone, Serialize)]
pub struct Permission {
    pub id: &'static str,
    pub label: &'static str,
    pub ready: bool,
    pub detail: String,
}

/// Probe every permission this host needs.
pub async fn probe(api: &LocalApi) -> Vec<Permission> {
    let portal = probe_portal().await;
    let portal_ready = portal.is_ok();
    let (portal_detail, input_detail) = match &portal {
        Ok((screencast, remote)) => (
            format!(
                "XDG Desktop Portal ScreenCast {screencast} and RemoteDesktop {remote}. \
                 The agent asks for one screen and one pointer when a session starts."
            ),
            format!("Same portal session as capture (RemoteDesktop {remote})."),
        ),
        Err(error) => (error.clone(), error.clone()),
    };

    vec![
        Permission {
            id: "capture",
            label: "Screen capture",
            ready: portal_ready,
            detail: portal_detail,
        },
        Permission {
            id: "input",
            label: "Keyboard and pointer",
            ready: portal_ready,
            detail: input_detail,
        },
        probe_session(),
        probe_tailnet(api).await,
    ]
}

async fn probe_portal() -> Result<(u32, u32), String> {
    use ashpd::desktop::remote_desktop::RemoteDesktop;
    use ashpd::desktop::screencast::Screencast;

    let screencast = Screencast::new()
        .await
        .map_err(|error| format!("XDG Desktop Portal ScreenCast unavailable: {error}"))?;
    let remote = RemoteDesktop::new()
        .await
        .map_err(|error| format!("XDG Desktop Portal RemoteDesktop unavailable: {error}"))?;
    Ok((screencast.version(), remote.version()))
}

fn probe_session() -> Permission {
    if let Some(display) = non_empty_env("WAYLAND_DISPLAY") {
        return Permission {
            id: "session",
            label: "Desktop session",
            ready: true,
            detail: format!("Wayland session on {display}."),
        };
    }
    if let Some(display) = non_empty_env("DISPLAY") {
        return Permission {
            id: "session",
            label: "Desktop session",
            ready: true,
            detail: format!("X11 session on {display}."),
        };
    }
    if let Some(socket) = find_wayland_socket() {
        return Permission {
            id: "session",
            label: "Desktop session",
            ready: true,
            detail: format!("Wayland session on {}.", socket.display()),
        };
    }
    Permission {
        id: "session",
        label: "Desktop session",
        ready: false,
        detail: "No graphical session is running. Capture is impossible until a user logs in; \
                 the agent keeps serving and re-checks every few seconds."
            .into(),
    }
}

fn non_empty_env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// Look for a live Wayland socket in the runtime directory. The display
/// variable is not inherited by every launcher, so the socket is authoritative.
fn find_wayland_socket() -> Option<std::path::PathBuf> {
    find_wayland_socket_in(Path::new(&std::env::var_os("XDG_RUNTIME_DIR")?))
}

fn find_wayland_socket_in(dir: &Path) -> Option<std::path::PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("wayland-") && !name.contains(".lock"))
        {
            continue;
        }
        if std::fs::metadata(&path).is_ok_and(|metadata| is_socket(&metadata)) {
            return Some(path);
        }
    }
    None
}

fn is_socket(metadata: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        metadata.file_type().is_socket()
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        false
    }
}

async fn probe_tailnet(api: &LocalApi) -> Permission {
    match api.status().await {
        Ok(status) if status.backend_state == "Running" => Permission {
            id: "tailnet",
            label: "Tailscale",
            ready: true,
            detail: format!(
                "{} on {} ({}).",
                status.dns_name, status.magic_dns_suffix, status.version
            ),
        },
        Ok(status) => Permission {
            id: "tailnet",
            label: "Tailscale",
            ready: false,
            detail: format!(
                "tailscaled is {}; run `tailscale up` and log in.",
                if status.backend_state.is_empty() {
                    "not connected"
                } else {
                    &status.backend_state
                }
            ),
        },
        Err(error) => Permission {
            id: "tailnet",
            label: "Tailscale",
            ready: false,
            detail: format!("tailscaled LocalAPI unavailable: {error}"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wayland_socket_is_detected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wayland-9");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        assert_eq!(find_wayland_socket_in(dir.path()), Some(path));
        drop(listener);
    }
}
