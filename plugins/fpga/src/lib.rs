//! FPGA plugin: drives RF attenuator lines via a socket bridge.
//!
//! Module mapping (from board pin map):
//! - module 1 → LE1 / LE2
//! - module 2 → LE3 / LE4
//! - module 3 → LE5 / LE6
//! - module 4 → LE7 / LE8
//!
//! `module <n> atten <code>` shifts an 8-bit code and pulses the module's
//! primary LE (LE1, LE3, LE5, or LE7).

use repeater_core::error::{Error, Result};
use repeater_core::plugin::{Command, Plugin, PluginContext, PluginResponse, UserInfo};
use serde::Deserialize;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Primary LE index (1..8) for a module's first attenuator channel.
pub fn primary_le_for_module(module: u8) -> Result<u8> {
    match module {
        1 => Ok(1),
        2 => Ok(3),
        3 => Ok(5),
        4 => Ok(7),
        _ => Err(Error::msg(format!(
            "FPGA attenuator supports modules 1..4, got {module}"
        ))),
    }
}

pub fn secondary_le_for_module(module: u8) -> Result<u8> {
    Ok(primary_le_for_module(module)? + 1)
}

#[derive(Debug, Deserialize)]
struct BridgeStatus {
    ok: bool,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    latches: Vec<u8>,
}

pub struct FpgaBridge {
    path: PathBuf,
}

impl FpgaBridge {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn rpc(&self, req: &serde_json::Value) -> Result<serde_json::Value> {
        let mut stream = UnixStream::connect(&self.path).map_err(|e| {
            Error::Plugin(format!("FPGA bridge connect {}: {e}", self.path.display()))
        })?;
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
        stream.set_write_timeout(Some(Duration::from_secs(5))).ok();
        let line = serde_json::to_string(req)? + "\n";
        stream.write_all(line.as_bytes())?;
        let mut reader = BufReader::new(stream);
        let mut resp = String::new();
        reader.read_line(&mut resp)?;
        serde_json::from_str(resp.trim()).map_err(|e| Error::Plugin(format!("bad FPGA JSON: {e}")))
    }

    pub fn ping(&self) -> Result<()> {
        let v = self.rpc(&serde_json::json!({"op": "ping"}))?;
        if v.get("ok").and_then(|x| x.as_bool()) == Some(true) {
            Ok(())
        } else {
            Err(Error::Plugin("FPGA bridge ping failed".into()))
        }
    }

    pub fn reset(&self) -> Result<()> {
        let v = self.rpc(&serde_json::json!({"op": "reset"}))?;
        if v.get("ok").and_then(|x| x.as_bool()) != Some(true) {
            return Err(Error::Plugin("FPGA reset failed".into()));
        }
        Ok(())
    }

    pub fn set_att(&self, le: u8, code: u8) -> Result<Vec<u8>> {
        let v = self.rpc(&serde_json::json!({
            "op": "set_att",
            "le": le,
            "code": code,
        }))?;
        let st: BridgeStatus = serde_json::from_value(v)?;
        if !st.ok {
            return Err(Error::Plugin(
                st.error.unwrap_or_else(|| "set_att failed".into()),
            ));
        }
        Ok(st.latches)
    }

    pub fn latches(&self) -> Result<Vec<u8>> {
        let v = self.rpc(&serde_json::json!({"op": "status"}))?;
        let st: BridgeStatus = serde_json::from_value(v)?;
        if !st.ok {
            return Err(Error::Plugin("status failed".into()));
        }
        Ok(st.latches)
    }
}

pub struct FpgaPlugin {
    bridge: Option<FpgaBridge>,
}

impl FpgaPlugin {
    pub fn new(socket: Option<PathBuf>) -> Self {
        Self {
            bridge: socket.map(FpgaBridge::new),
        }
    }

    pub fn with_env() -> Self {
        let path = std::env::var("REPEATER_FPGA_SOCK")
            .ok()
            .map(PathBuf::from)
            .or_else(|| {
                let p = PathBuf::from("/tmp/repeater-fpga.sock");
                if p.exists() {
                    Some(p)
                } else {
                    None
                }
            });
        Self::new(path)
    }

    pub fn bridge(&self) -> Result<&FpgaBridge> {
        self.bridge
            .as_ref()
            .ok_or_else(|| Error::Plugin("FPGA bridge not configured (REPEATER_FPGA_SOCK)".into()))
    }
}

impl Plugin for FpgaPlugin {
    fn name(&self) -> &str {
        "fpga"
    }

    fn init(&mut self, ctx: &mut PluginContext) -> Result<()> {
        match &self.bridge {
            Some(b) => {
                b.ping()?;
                ctx.logs
                    .info(format!("fpga plugin connected to {}", b.path().display()));
            }
            None => ctx
                .logs
                .warn("fpga plugin: no bridge socket; attenuator commands unavailable"),
        }
        Ok(())
    }

    fn handle_command(&mut self, cmd: &Command, user: &UserInfo) -> Result<Option<PluginResponse>> {
        let Command::Raw { line } = cmd else {
            return Ok(None);
        };
        let parts: Vec<&str> = line.split_whitespace().collect();
        match parts.as_slice() {
            ["fpga", "status"] => {
                let latches = self.bridge()?.latches()?;
                Ok(Some(PluginResponse::ok(format!("latches={latches:?}"))))
            }
            ["fpga", "reset"] => {
                if !user.role.can_configure() {
                    return Err(Error::PermissionDenied("fpga reset requires admin".into()));
                }
                self.bridge()?.reset()?;
                Ok(Some(PluginResponse::ok("FPGA bridge reset")))
            }
            ["module", mod_s, "atten", code_s] | ["module", mod_s, "att", code_s] => {
                if !user.role.can_configure() {
                    return Err(Error::PermissionDenied(
                        "set attenuator requires admin".into(),
                    ));
                }
                let module: u8 = mod_s
                    .parse()
                    .map_err(|_| Error::msg(format!("invalid module: {mod_s}")))?;
                let code: u8 = code_s
                    .parse()
                    .map_err(|_| Error::msg(format!("invalid atten code: {code_s}")))?;
                let le = primary_le_for_module(module)?;
                let before = self.bridge()?.latches().unwrap_or_default();
                let latches = self.bridge()?.set_att(le, code)?;
                let idx = (le - 1) as usize;
                if latches.get(idx).copied() != Some(code) {
                    return Err(Error::Plugin(format!(
                        "LE{le} expected code {code}, latches={latches:?}"
                    )));
                }
                // Ensure other LE latches unchanged (when we had a prior snapshot)
                if before.len() == 8 {
                    for (i, (a, b)) in before.iter().zip(latches.iter()).enumerate() {
                        if i != idx && a != b {
                            return Err(Error::Plugin(format!(
                                "unexpected latch change on LE{}: {a} -> {b}",
                                i + 1
                            )));
                        }
                    }
                }
                Ok(Some(
                    PluginResponse::ok(format!(
                        "Module {module} atten code {code} latched on LE{le}"
                    ))
                    .with_data(serde_json::json!({
                        "module": module,
                        "le": le,
                        "code": code,
                        "latches": latches,
                    })),
                ))
            }
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_le_map() {
        assert_eq!(primary_le_for_module(1).unwrap(), 1);
        assert_eq!(secondary_le_for_module(1).unwrap(), 2);
        assert_eq!(primary_le_for_module(2).unwrap(), 3);
        assert_eq!(primary_le_for_module(3).unwrap(), 5);
        assert_eq!(primary_le_for_module(4).unwrap(), 7);
        assert!(primary_le_for_module(5).is_err());
    }
}
