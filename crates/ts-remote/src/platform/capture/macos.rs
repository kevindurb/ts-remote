//! macOS capture through ScreenCaptureKit.

use super::{Capture, Display, Error};

/// Capture backed by ScreenCaptureKit.
pub struct ScreenCaptureKit {
    _private: (),
}

impl ScreenCaptureKit {
    /// Create a backend handle.
    pub fn new() -> Self {
        Self { _private: () }
    }
}

impl Default for ScreenCaptureKit {
    fn default() -> Self {
        Self::new()
    }
}

impl Capture for ScreenCaptureKit {
    fn displays(&self) -> Result<Vec<Display>, Error> {
        Err(Error::new(
            "ScreenCaptureKit is not wired up yet; capture work starts in section 9",
        ))
    }
}
