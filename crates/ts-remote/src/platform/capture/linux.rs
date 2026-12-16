//! Linux capture through the XDG Desktop Portal `ScreenCast` interface.

use super::{Capture, Display, Error};

/// Capture backed by a portal `ScreenCast` session and its `PipeWire` stream.
pub struct PortalCapture {
    _private: (),
}

impl PortalCapture {
    /// Create a backend handle. No portal session is opened until capture
    /// starts.
    pub fn new() -> Self {
        Self { _private: () }
    }
}

impl Default for PortalCapture {
    fn default() -> Self {
        Self::new()
    }
}

impl Capture for PortalCapture {
    fn displays(&self) -> Result<Vec<Display>, Error> {
        Err(Error::new(
            "portal ScreenCast is not wired up yet; capture work starts in section 4",
        ))
    }
}
