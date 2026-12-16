//! macOS injection through `CGEventPost`.

use super::{Error, Input};

/// Input injection through Quartz event posting.
pub struct CgEventPost {
    _private: (),
}

impl CgEventPost {
    /// Create a backend handle.
    pub fn new() -> Self {
        Self { _private: () }
    }
}

impl Default for CgEventPost {
    fn default() -> Self {
        Self::new()
    }
}

impl Input for CgEventPost {
    fn readiness(&self) -> Result<(), Error> {
        Err(Error::new(
            "CGEventPost is not wired up yet; input work starts in section 9",
        ))
    }
}
