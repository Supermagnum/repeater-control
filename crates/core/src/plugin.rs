//! In-process plugin trait and shared context.
//!
//! External integrations use the Unix-socket JSON protocol instead
//! (see `protocol` module and `docs/plugins.md`).

use crate::error::Result;
use crate::event::Event;
use crate::log_buffer::LogBuffer;
use crate::safety::BatteryState;
use crate::session::{Role, User};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// User identity exposed to plugins (for mapping external identities).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserInfo {
    pub callsign: String,
    pub role: Role,
}

impl From<&User> for UserInfo {
    fn from(u: &User) -> Self {
        Self {
            callsign: u.callsign.clone(),
            role: u.role,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    /// Raw text command line (CLI / socket).
    Raw { line: String },
    /// Plugin-specific payload.
    Plugin {
        name: String,
        action: String,
        args: serde_json::Value,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PluginResponse {
    pub ok: bool,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

impl PluginResponse {
    pub fn ok(message: impl Into<String>) -> Self {
        Self {
            ok: true,
            message: message.into(),
            data: None,
        }
    }

    pub fn err(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            message: message.into(),
            data: None,
        }
    }

    pub fn with_data(mut self, data: serde_json::Value) -> Self {
        self.data = Some(data);
        self
    }
}

/// Inbox so the battery plugin can push readings into SafetyMonitor via Engine::tick.
pub type BatteryInbox = Arc<Mutex<Option<BatteryState>>>;

/// Shared services available to plugins during `init` and command handling.
pub struct PluginContext {
    pub logs: Arc<LogBuffer>,
    /// When set, plugins may push a BatteryState for the engine to apply.
    pub battery_inbox: Option<BatteryInbox>,
}

impl PluginContext {
    pub fn push_battery(&self, state: BatteryState) {
        if let Some(inbox) = &self.battery_inbox {
            *inbox.lock() = Some(state);
        }
    }
}

/// In-process plugin interface. Registered via cargo features / engine registration.
pub trait Plugin: Send {
    fn name(&self) -> &str;

    fn init(&mut self, ctx: &mut PluginContext) -> Result<()> {
        let _ = ctx;
        Ok(())
    }

    /// Return `Ok(None)` if this plugin does not handle the command.
    fn handle_command(&mut self, cmd: &Command, user: &UserInfo) -> Result<Option<PluginResponse>> {
        let _ = (cmd, user);
        Ok(None)
    }

    fn on_event(&mut self, event: &Event) -> Result<()> {
        let _ = event;
        Ok(())
    }

    /// Periodic work (e.g. Modbus poll). Default: no-op.
    fn tick(&mut self, ctx: &mut PluginContext) -> Result<()> {
        let _ = ctx;
        Ok(())
    }

    fn shutdown(&mut self) -> Result<()> {
        Ok(())
    }
}
