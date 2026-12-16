//! Keyboard and pointer injection.
//!
//! Events are expressed in host-neutral terms: keys travel as physical
//! positions (evdev-shaped codes), the pointer as absolute or relative motion.
//! Each backend maps those onto its own injection API.

use std::fmt;

/// An injection failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(String);

impl Error {
    /// Build an error from a displayable message.
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// The injection contract every platform backend satisfies.
pub trait Input: Send {
    /// Report whether injection can work right now: permission granted and the
    /// platform session open.
    fn readiness(&self) -> Result<(), Error>;
}

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

/// Open the input backend for this platform.
pub fn open() -> Box<dyn Input> {
    #[cfg(target_os = "linux")]
    {
        Box::new(linux::PortalInput::new())
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::SendInput::new())
    }
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::CgEventPost::new())
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        Box::new(Unsupported)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
struct Unsupported;

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
impl Input for Unsupported {
    fn readiness(&self) -> Result<(), Error> {
        Err(Error::new("no input backend for this platform"))
    }
}
