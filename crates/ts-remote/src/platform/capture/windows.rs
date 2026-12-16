//! Windows capture through DXGI Desktop Duplication.

use super::{Capture, Display, Error};

/// Capture backed by DXGI Desktop Duplication.
pub struct DxgiCapture {
    _private: (),
}

impl DxgiCapture {
    /// Create a backend handle.
    pub fn new() -> Self {
        Self { _private: () }
    }
}

impl Default for DxgiCapture {
    fn default() -> Self {
        Self::new()
    }
}

impl Capture for DxgiCapture {
    fn displays(&self) -> Result<Vec<Display>, Error> {
        Err(Error::new(
            "DXGI Desktop Duplication is not wired up yet; capture work starts in section 8",
        ))
    }
}
