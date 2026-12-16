//! Configuration loaded from `/etc/repeater-control/config.toml` (or a test path).

use crate::error::{Error, Result};
use crate::session::Role;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_CONFIG_PATH: &str = "/etc/repeater-control/config.toml";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Config {
    #[serde(default)]
    pub pa: PaConfig,
    #[serde(default)]
    pub battery: BatteryConfig,
    #[serde(default)]
    pub socket: SocketConfig,
    #[serde(default)]
    pub modules: ModulesConfig,
    #[serde(default)]
    pub flowgraphs: FlowgraphsConfig,
    /// Extra callsigns/roles merged into the session table on load and reload.
    /// Built-in defaults (`SYSOP` admin, `N0CALL` user) always remain unless
    /// overridden here with the same callsign.
    #[serde(default)]
    pub users: Vec<UserConfig>,
}

/// One entry in the `[[users]]` table of `config.toml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserConfig {
    pub callsign: String,
    pub role: Role,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PaConfig {
    /// Alarm threshold in degrees Celsius.
    #[serde(default = "default_alarm_c")]
    pub alarm_c: f64,
    /// TX shutdown threshold in degrees Celsius.
    #[serde(default = "default_shutdown_c")]
    pub shutdown_c: f64,
}

fn default_alarm_c() -> f64 {
    45.0
}

fn default_shutdown_c() -> f64 {
    50.0
}

impl Default for PaConfig {
    fn default() -> Self {
        Self {
            alarm_c: default_alarm_c(),
            shutdown_c: default_shutdown_c(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BatteryConfig {
    /// Periodic log interval in seconds (default 30 minutes).
    #[serde(default = "default_log_interval_secs")]
    pub log_interval_secs: u64,
    /// Serial device for Mean Well DRS Modbus RTU (e.g. `/dev/ttyUSB0`).
    #[serde(default = "default_battery_port")]
    pub port: String,
    /// Modbus RTU slave ID (DRS default 0x83).
    #[serde(default = "default_battery_slave_id")]
    pub slave_id: u8,
    /// How often the battery plugin polls the PSU (seconds).
    #[serde(default = "default_poll_interval_secs")]
    pub poll_interval_secs: u64,
    /// Seed usable capacity (Ah) before self-learning converges.
    #[serde(default = "default_nominal_ah")]
    pub nominal_ah: f64,
}

fn default_log_interval_secs() -> u64 {
    30 * 60
}

fn default_battery_port() -> String {
    "/dev/ttyUSB0".into()
}

fn default_battery_slave_id() -> u8 {
    0x83
}

fn default_poll_interval_secs() -> u64 {
    10
}

fn default_nominal_ah() -> f64 {
    20.0
}

impl Default for BatteryConfig {
    fn default() -> Self {
        Self {
            log_interval_secs: default_log_interval_secs(),
            port: default_battery_port(),
            slave_id: default_battery_slave_id(),
            poll_interval_secs: default_poll_interval_secs(),
            nominal_ah: default_nominal_ah(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SocketConfig {
    #[serde(default = "default_socket_path")]
    pub path: PathBuf,
}

fn default_socket_path() -> PathBuf {
    PathBuf::from("/run/repeater-control/control.sock")
}

impl Default for SocketConfig {
    fn default() -> Self {
        Self {
            path: default_socket_path(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModulesConfig {
    #[serde(default = "default_max_modules")]
    pub max: u8,
}

fn default_max_modules() -> u8 {
    2
}

impl Default for ModulesConfig {
    fn default() -> Self {
        Self {
            max: default_max_modules(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FlowgraphsConfig {
    /// Directory searched for `.grc` files when a bare name is given.
    #[serde(default = "default_flowgraph_dir")]
    pub dir: PathBuf,
}

fn default_flowgraph_dir() -> PathBuf {
    PathBuf::from("/var/lib/repeater-control/flowgraphs")
}

impl Default for FlowgraphsConfig {
    fn default() -> Self {
        Self {
            dir: default_flowgraph_dir(),
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path)
            .map_err(|e| Error::Config(format!("cannot read {}: {e}", path.display())))?;
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Result<Self> {
        toml::from_str(text).map_err(|e| Error::Config(format!("invalid TOML: {e}")))
    }

    pub fn validate(&self) -> Result<()> {
        if self.pa.alarm_c >= self.pa.shutdown_c {
            return Err(Error::Config(
                "pa.alarm_c must be less than pa.shutdown_c".into(),
            ));
        }
        if self.pa.shutdown_c <= 0.0 || self.pa.alarm_c <= -50.0 {
            return Err(Error::Config("unreasonable PA thresholds".into()));
        }
        if self.battery.poll_interval_secs == 0 {
            return Err(Error::Config(
                "battery.poll_interval_secs must be > 0".into(),
            ));
        }
        if self.battery.nominal_ah <= 0.0 {
            return Err(Error::Config("battery.nominal_ah must be > 0".into()));
        }
        for u in &self.users {
            let cs = u.callsign.trim();
            if cs.is_empty() {
                return Err(Error::Config("users[].callsign must be non-empty".into()));
            }
            if cs.contains(char::is_whitespace) {
                return Err(Error::Config(format!(
                    "users[].callsign must not contain whitespace: {cs:?}"
                )));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_defaults() {
        let cfg = Config::parse("").unwrap();
        assert_eq!(cfg.pa.alarm_c, 45.0);
        assert_eq!(cfg.pa.shutdown_c, 50.0);
        assert_eq!(cfg.battery.slave_id, 0x83);
        assert_eq!(cfg.battery.poll_interval_secs, 10);
        assert_eq!(cfg.battery.nominal_ah, 20.0);
    }

    #[test]
    fn parse_custom_thresholds() {
        let cfg = Config::parse(
            r#"
[pa]
alarm_c = 40
shutdown_c = 48
"#,
        )
        .unwrap();
        assert_eq!(cfg.pa.alarm_c, 40.0);
        assert_eq!(cfg.pa.shutdown_c, 48.0);
        cfg.validate().unwrap();
    }

    #[test]
    fn reject_inverted_thresholds() {
        let cfg = Config::parse(
            r#"
[pa]
alarm_c = 55
shutdown_c = 50
"#,
        )
        .unwrap();
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn parse_users_table() {
        let cfg = Config::parse(
            r#"
[[users]]
callsign = "LA1XYZ"
role = "admin"

[[users]]
callsign = "N1ABC"
role = "user"
"#,
        )
        .unwrap();
        assert_eq!(cfg.users.len(), 2);
        assert_eq!(cfg.users[0].callsign, "LA1XYZ");
        assert_eq!(cfg.users[0].role, Role::Admin);
        assert_eq!(cfg.users[1].role, Role::User);
        cfg.validate().unwrap();
    }

    #[test]
    fn reject_empty_callsign() {
        let cfg = Config::parse(
            r#"
[[users]]
callsign = "  "
role = "admin"
"#,
        )
        .unwrap();
        assert!(cfg.validate().is_err());
    }
}
