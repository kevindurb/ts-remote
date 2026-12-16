//! Platform-specific capture and input backends.
//!
//! Everything downstream of capture and input is shared. Each backend
//! implements the project-owned [`capture::Capture`] and [`input::Input`]
//! traits so a backend can be replaced without touching the pipeline.

pub mod capture;
pub mod input;

/// Name of the operating system this binary was built for.
pub const OS: &str = if cfg!(target_os = "linux") {
    "linux"
} else if cfg!(target_os = "windows") {
    "windows"
} else if cfg!(target_os = "macos") {
    "macos"
} else {
    "unsupported"
};
