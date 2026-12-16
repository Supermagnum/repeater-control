//! Core library for the repeater control system.
//!
//! Provides module management, safety limits, user/role sessions,
//! plugin APIs, time-source fallback, and the Unix-socket JSON protocol.

pub mod clock;
pub mod config;
pub mod engine;
pub mod error;
pub mod event;
pub mod log_buffer;
pub mod module;
pub mod plugin;
pub mod protocol;
pub mod safety;
pub mod session;
pub mod time_source;

pub use clock::{Clock, InstantClock, ManualClock};
pub use config::{BatteryConfig, Config, PaConfig, UserConfig};
pub use engine::Engine;
pub use error::{Error, Result};
pub use event::Event;
pub use module::{LoadedFlowgraph, Module, ModuleId, ModuleState, MAX_MODULES, MAX_POWER_W};
pub use plugin::{BatteryInbox, Command, Plugin, PluginContext, PluginResponse, UserInfo};
pub use protocol::{SocketRequest, SocketResponse};
pub use safety::{BatteryState, PaAction, SafetyMonitor};
pub use session::{Role, Session, SessionManager, User};
pub use time_source::{TimeSource, TimeSourceKind, TimeSourceManager};
