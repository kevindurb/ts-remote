//! Optional configuration.
//!
//! The agent runs with no configuration file. When one exists it may set the
//! peer allowlist, auto-approval, the approval window, the port, and whether
//! to register a Tailscale serve config. Unknown keys and invalid values are
//! rejected with the file and key named; they are never ignored.

use std::fmt;
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// Default window a pending controller request stays open.
pub const DEFAULT_APPROVAL_TIMEOUT_SECS: u64 = 60;

/// Whether the agent publishes itself through `tailscaled`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServeMode {
    /// Register a serve config when `LocalAPI` allows it.
    #[default]
    Auto,
    /// Never touch the tailnet; serve on the local/tailnet bind only.
    Off,
}

/// Parsed configuration with documented defaults.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Logins (`name@example`) or tags (`tag:devices`) admitted to request
    /// control. Empty admits any user device on the tailnet.
    pub allow: Vec<String>,
    /// Peers that are approved without a host prompt, by login or tag.
    pub auto_approve: Vec<String>,
    /// Seconds an unanswered approval request stays open before denial.
    pub approval_timeout_secs: u64,
    /// Loopback port; `0` picks a free one for this run.
    pub port: u16,
    /// Serve registration behaviour.
    pub serve: ServeMode,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            allow: Vec::new(),
            auto_approve: Vec::new(),
            approval_timeout_secs: DEFAULT_APPROVAL_TIMEOUT_SECS,
            port: 0,
            serve: ServeMode::Auto,
        }
    }
}

/// A configuration file that exists but cannot be used.
#[derive(Debug)]
pub struct ConfigError {
    pub path: PathBuf,
    pub message: String,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.message)
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    /// Parse a configuration file.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|error| ConfigError {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
        let config: Self = toml::from_str(&text).map_err(|error| ConfigError {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
        config.validate(path)?;
        Ok(config)
    }

    /// Load the default configuration file when it exists, otherwise use
    /// defaults. An explicit `--config` path must exist.
    pub fn discover(explicit: Option<&Path>) -> Result<Self, ConfigError> {
        if let Some(path) = explicit {
            return Self::load(path);
        }
        match default_path() {
            Some(path) if path.exists() => Self::load(&path),
            _ => Ok(Self::default()),
        }
    }

    fn validate(&self, path: &Path) -> Result<(), ConfigError> {
        if self.approval_timeout_secs == 0 {
            return Err(ConfigError {
                path: path.to_path_buf(),
                message: "approval_timeout_secs must be greater than zero".into(),
            });
        }
        Ok(())
    }
}

/// `$XDG_CONFIG_HOME/ts-remote/config.toml`, falling back to
/// `~/.config/ts-remote/config.toml`.
pub fn default_path() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME") {
        return Some(PathBuf::from(dir).join("ts-remote/config.toml"));
    }
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config/ts-remote/config.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Config, ConfigError> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, text).unwrap();
        Config::load(&path)
    }

    #[test]
    fn defaults_need_no_file() {
        let config = Config::default();
        assert_eq!(config.allow.len(), 0);
        assert_eq!(config.approval_timeout_secs, DEFAULT_APPROVAL_TIMEOUT_SECS);
        assert_eq!(config.serve, ServeMode::Auto);
    }

    #[test]
    fn unknown_key_is_named() {
        let error = parse("allow = []\nwat = true\n").unwrap_err();
        assert!(error.message.contains("wat"), "{}", error.message);
    }

    #[test]
    fn zero_timeout_is_rejected() {
        let error = parse("approval_timeout_secs = 0\n").unwrap_err();
        assert!(error.message.contains("approval_timeout_secs"));
    }

    #[test]
    fn serve_mode_parses() {
        assert_eq!(parse("serve = \"off\"\n").unwrap().serve, ServeMode::Off);
    }
}
