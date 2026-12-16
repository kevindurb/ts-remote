//! Linux injection through the portal `RemoteDesktop` interface.

use super::{Error, Input};

/// Input injection through the same portal session used for capture.
pub struct PortalInput {
    _private: (),
}

impl PortalInput {
    /// Create a backend handle. The portal session is opened at agent start.
    pub fn new() -> Self {
        Self { _private: () }
    }
}

impl Default for PortalInput {
    fn default() -> Self {
        Self::new()
    }
}

impl Input for PortalInput {
    fn readiness(&self) -> Result<(), Error> {
        Err(Error::new(
            "portal RemoteDesktop session is not opened yet; input work starts in section 5",
        ))
    }
}
