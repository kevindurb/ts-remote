//! Desktop capture.
//!
//! A backend enumerates the available desktop sources and captures exactly one
//! of them. Frames are delivered as BGRA so the shared encoder path owns all
//! pixel conversion.

use std::fmt;

/// A capturable desktop source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Display {
    /// Backend-defined identifier, stable for the lifetime of the process.
    pub id: String,
    /// Human-readable name shown on the setup and status pages.
    pub name: String,
    /// Current width in physical pixels.
    pub width: u32,
    /// Current height in physical pixels.
    pub height: u32,
}

/// A capture pipeline failure.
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

/// The capture contract every platform backend satisfies.
pub trait Capture: Send {
    /// List the sources that can currently be captured.
    fn displays(&self) -> Result<Vec<Display>, Error>;
}

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

/// Open the capture backend for this platform.
pub fn open() -> Box<dyn Capture> {
    #[cfg(target_os = "linux")]
    {
        Box::new(linux::PortalCapture::new())
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::DxgiCapture::new())
    }
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::ScreenCaptureKit::new())
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        Box::new(Unsupported)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
struct Unsupported;

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
impl Capture for Unsupported {
    fn displays(&self) -> Result<Vec<Display>, Error> {
        Err(Error::new("no capture backend for this platform"))
    }
}
