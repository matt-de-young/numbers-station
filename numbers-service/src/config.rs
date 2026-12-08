use std::net::{Ipv6Addr, SocketAddr};
use std::num::{NonZeroU64, NonZeroUsize};

use figment::Figment;
use figment::providers::Env;
use serde::Deserialize;

/// Service configuration. See [`Config::load`].
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Address to listen on.
    pub address: SocketAddr,
    /// Maximum number of stations that can exist at once.
    pub max_stations: NonZeroUsize,
    /// How often to look for inactive stations, in seconds.
    pub cleanup_interval_secs: NonZeroU64,
    /// How long a station with no listeners is kept, in seconds.
    pub inactive_threshold_secs: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            address: SocketAddr::from((Ipv6Addr::LOCALHOST, 50051)),
            max_stations: NonZeroUsize::new(100).unwrap(),
            cleanup_interval_secs: NonZeroU64::new(60).unwrap(),
            inactive_threshold_secs: 3600,
        }
    }
}

impl Config {
    /// Loads config from `NUMBERS_*` environment variables, e.g.
    /// `NUMBERS_MAX_STATIONS`. Unset variables keep their defaults.
    ///
    /// # Errors
    ///
    /// Returns an error if a variable can't be parsed, or is zero where that
    /// isn't allowed.
    pub fn load() -> Result<Self, Box<figment::Error>> {
        // Not `.split("_")`: the field names contain underscores.
        Figment::new()
            .merge(Env::prefixed("NUMBERS_"))
            .extract()
            .map_err(Box::new)
    }
}

#[cfg(test)]
#[expect(
    clippy::result_large_err,
    reason = "figment::Jail requires closures returning figment::Result"
)]
mod tests {
    use super::*;
    use figment::Jail;

    #[test]
    fn reads_multi_word_env_vars() {
        Jail::expect_with(|jail| {
            jail.set_env("NUMBERS_MAX_STATIONS", "7");
            jail.set_env("NUMBERS_CLEANUP_INTERVAL_SECS", "5");
            jail.set_env("NUMBERS_INACTIVE_THRESHOLD_SECS", "30");
            jail.set_env("NUMBERS_ADDRESS", "0.0.0.0:6000");
            let config = Config::load().unwrap();
            assert_eq!(config.max_stations.get(), 7);
            assert_eq!(config.cleanup_interval_secs.get(), 5);
            assert_eq!(config.inactive_threshold_secs, 30);
            assert_eq!(config.address, "0.0.0.0:6000".parse().unwrap());
            Ok(())
        });
    }

    #[test]
    fn rejects_zero_values() {
        Jail::expect_with(|jail| {
            jail.set_env("NUMBERS_CLEANUP_INTERVAL_SECS", "0");
            assert!(Config::load().is_err());
            jail.set_env("NUMBERS_CLEANUP_INTERVAL_SECS", "5");
            jail.set_env("NUMBERS_MAX_STATIONS", "0");
            assert!(Config::load().is_err());
            Ok(())
        });
    }
}
