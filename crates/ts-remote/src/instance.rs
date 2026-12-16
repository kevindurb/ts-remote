//! A single instance owns the machine.
//!
//! The first process listens on a per-user Unix socket; a second launch reads
//! the running instance's status URL from that socket, opens it, and exits
//! instead of starting a competing listener. A stale socket is replaced.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

const QUERY_TIMEOUT: Duration = Duration::from_millis(700);

/// What this launch found.
pub enum Outcome {
    /// This process owns the machine and must serve.
    Primary(Instance),
    /// Another process is already serving at this URL.
    Existing(String),
}

/// The held lock. Dropping it removes the socket.
pub struct Instance {
    path: PathBuf,
    url: Arc<Mutex<Option<String>>>,
}

impl Instance {
    /// Publish the status URL a second launch should open.
    pub fn set_url(&self, url: impl Into<String>) {
        if let Ok(mut slot) = self.url.lock() {
            *slot = Some(url.into());
        }
    }

    /// The socket this instance owns.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Bind the instance socket, or report the URL of the instance that holds it.
///
/// # Errors
/// Fails when the runtime directory cannot be created or the socket cannot be
/// bound for a reason other than an existing listener.
pub async fn acquire() -> io::Result<Outcome> {
    acquire_at(socket_path()).await
}

async fn acquire_at(path: PathBuf) -> io::Result<Outcome> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    match bind(&path) {
        Ok(listener) => Ok(Outcome::Primary(spawn(listener, path))),
        Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
            if let Ok(url) = query(&path).await {
                return Ok(Outcome::Existing(url));
            }
            // Stale socket: nothing answered, so replace it.
            std::fs::remove_file(&path)?;
            let listener = bind(&path)?;
            Ok(Outcome::Primary(spawn(listener, path)))
        }
        Err(error) => Err(error),
    }
}

fn spawn(listener: UnixListener, path: PathBuf) -> Instance {
    let url = Arc::new(Mutex::new(None));
    let shared = Arc::clone(&url);
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let url = shared
                .lock()
                .ok()
                .and_then(|slot| slot.clone())
                .unwrap_or_default();
            tokio::spawn(async move {
                let mut buf = [0_u8; 64];
                let _ = stream.read(&mut buf).await;
                let _ = stream.write_all(format!("{url}\n").as_bytes()).await;
            });
        }
    });
    Instance { path, url }
}

fn bind(path: &Path) -> io::Result<UnixListener> {
    UnixListener::bind(path)
}

async fn query(path: &Path) -> io::Result<String> {
    let mut stream = tokio::time::timeout(QUERY_TIMEOUT, UnixStream::connect(path))
        .await
        .map_err(|_| io::Error::other("instance socket timed out"))??;
    stream.write_all(b"url\n").await?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    tokio::time::timeout(QUERY_TIMEOUT, reader.read_line(&mut line))
        .await
        .map_err(|_| io::Error::other("instance URL timed out"))??;
    let url = line.trim().to_string();
    if url.is_empty() {
        return Err(io::Error::other("instance has no URL yet"));
    }
    Ok(url)
}

fn socket_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        return PathBuf::from(dir).join("ts-remote/instance.sock");
    }
    let user = std::env::var("USER").unwrap_or_else(|_| "unknown".into());
    std::env::temp_dir().join(format!("ts-remote-{user}.sock"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn second_acquire_reports_the_first() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("instance.sock");

        let listener = bind(&path).unwrap();
        let instance = spawn(listener, path.clone());
        instance.set_url("http://127.0.0.1:1234");

        let url = query(&path).await.unwrap();
        assert_eq!(url, "http://127.0.0.1:1234");
    }

    #[tokio::test]
    async fn stale_socket_is_replaced() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("instance.sock");
        {
            let _listener = UnixListener::bind(&path).unwrap();
        }
        // The listener is gone but the file entry remains (in this case Tokio
        // removes it on drop only if it created it, so create it explicitly).
        let _ = std::fs::write(&path, b"");
        match acquire_at(path.clone()).await.unwrap() {
            Outcome::Primary(_) => {}
            Outcome::Existing(url) => panic!("unexpected existing instance at {url}"),
        }
    }

}
