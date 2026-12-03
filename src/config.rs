//! Runtime configuration, read from environment variables.

use std::fmt;
use std::net::SocketAddr;

pub const DEFAULT_BIND: &str = "0.0.0.0:8080";
pub const DEFAULT_DATABASE_URL: &str = "sqlite://data/hometrainer.db";
pub const DEFAULT_BASE_URL: &str = "http://localhost:8080";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// `BIND`: address the HTTP server listens on.
    pub bind: SocketAddr,
    /// `DATABASE_URL`: SQLite connection string.
    pub database_url: String,
    /// `BASE_URL`: public URL of the app (used for invite and share links), without trailing slash.
    pub base_url: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ConfigError {
    InvalidBind(String),
    InvalidBaseUrl(String),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidBind(v) => {
                write!(f, "BIND must be an address like 0.0.0.0:8080, got {v:?}")
            }
            Self::InvalidBaseUrl(v) => {
                write!(f, "BASE_URL must start with http:// or https://, got {v:?}")
            }
        }
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    /// Cookies get the `Secure` flag when the public URL is HTTPS.
    pub fn secure_cookies(&self) -> bool {
        self.base_url.starts_with("https://")
    }

    /// Reads the configuration from the process environment.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Builds the configuration from any key → value lookup (testable without touching the env).
    /// Unset or blank variables fall back to their defaults.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let get = |key: &str, default: &str| {
            lookup(key)
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| default.to_owned())
        };

        let bind_raw = get("BIND", DEFAULT_BIND);
        let bind = bind_raw
            .parse()
            .map_err(|_| ConfigError::InvalidBind(bind_raw.clone()))?;

        let database_url = get("DATABASE_URL", DEFAULT_DATABASE_URL);

        let base_url = get("BASE_URL", DEFAULT_BASE_URL);
        if !(base_url.starts_with("http://") || base_url.starts_with("https://")) {
            return Err(ConfigError::InvalidBaseUrl(base_url));
        }
        let base_url = base_url.trim_end_matches('/').to_owned();

        Ok(Self {
            bind,
            database_url,
            base_url,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn config(vars: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let map: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        Config::from_lookup(|k| map.get(k).cloned())
    }

    #[test]
    fn defaults_when_nothing_is_set() {
        let c = config(&[]).unwrap();
        assert_eq!(c.bind, "0.0.0.0:8080".parse().unwrap());
        assert_eq!(c.database_url, DEFAULT_DATABASE_URL);
        assert_eq!(c.base_url, DEFAULT_BASE_URL);
    }

    #[test]
    fn blank_values_fall_back_to_defaults() {
        let c = config(&[("BIND", "  "), ("BASE_URL", "")]).unwrap();
        assert_eq!(c.bind, "0.0.0.0:8080".parse().unwrap());
        assert_eq!(c.base_url, DEFAULT_BASE_URL);
    }

    #[test]
    fn reads_values_and_strips_trailing_slash() {
        let c = config(&[
            ("BIND", "127.0.0.1:3000"),
            ("DATABASE_URL", "sqlite:///data/app.db"),
            ("BASE_URL", "https://ride.example.org/"),
        ])
        .unwrap();
        assert_eq!(c.bind, "127.0.0.1:3000".parse().unwrap());
        assert_eq!(c.database_url, "sqlite:///data/app.db");
        assert_eq!(c.base_url, "https://ride.example.org");
    }

    #[test]
    fn rejects_bad_bind() {
        assert_eq!(
            config(&[("BIND", "8080")]),
            Err(ConfigError::InvalidBind("8080".into()))
        );
    }

    #[test]
    fn rejects_base_url_without_scheme() {
        assert!(matches!(
            config(&[("BASE_URL", "ride.example.org")]),
            Err(ConfigError::InvalidBaseUrl(_))
        ));
    }
}
