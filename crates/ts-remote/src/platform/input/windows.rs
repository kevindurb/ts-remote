//! Windows injection through `SendInput`.

use super::{Error, Input};

/// Input injection through the Win32 `SendInput` API.
pub struct SendInput {
    _private: (),
}

impl SendInput {
    /// Create a backend handle.
    pub fn new() -> Self {
        Self { _private: () }
    }
}

impl Default for SendInput {
    fn default() -> Self {
        Self::new()
    }
}

impl Input for SendInput {
    fn readiness(&self) -> Result<(), Error> {
        Err(Error::new(
            "SendInput is not wired up yet; input work starts in section 8",
        ))
    }
}
