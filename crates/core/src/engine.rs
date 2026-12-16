//! Central control engine: commands, modules, safety, plugins, config reload.

use crate::clock::{Clock, InstantClock};
use crate::config::Config;
use crate::error::{Error, Result};
use crate::event::Event;
use crate::log_buffer::LogBuffer;
use crate::module::{LoadedFlowgraph, ModuleBank, ModuleId};
use crate::plugin::{BatteryInbox, Command, Plugin, PluginContext, PluginResponse, UserInfo};
use crate::protocol::{SocketRequest, SocketResponse};
use crate::safety::SafetyMonitor;
use crate::session::{Role, Session, SessionManager, User};
use crate::time_source::TimeSourceManager;
use parking_lot::Mutex;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Parses `rx_freq` / `tx_freq` variable values from a `.grc` YAML/XML text.
pub fn parse_grc_frequencies(content: &str) -> (Option<f64>, Option<f64>) {
    let rx = extract_grc_var(content, "rx_freq");
    let tx = extract_grc_var(content, "tx_freq");
    (rx, tx)
}

fn extract_grc_var(content: &str, name: &str) -> Option<f64> {
    // GNU Radio 3.10+ GRC is YAML. Look for a variable block named `name` with a value.
    // Also support simple `name: value` assignments used in our test flowgraphs.
    let mut lines = content.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        let is_named_block = trimmed == format!("name: {name}")
            || trimmed == format!("name: '{name}'")
            || trimmed == format!("- name: {name}")
            || trimmed == format!("- name: '{name}'");
        if is_named_block {
            // Scan following lines for value: under parameters:
            for _ in 0..40 {
                if let Some(next) = lines.next() {
                    let t = next.trim();
                    if let Some(rest) = t.strip_prefix("value:") {
                        return parse_freq_value(rest.trim());
                    }
                    // Next block started without a value.
                    if t.starts_with("- name:") {
                        break;
                    }
                } else {
                    break;
                }
            }
        }
        // Inline: rx_freq: 145600000 or rx_freq = 145.6e6
        if let Some(rest) = trimmed.strip_prefix(&format!("{name}:")) {
            return parse_freq_value(rest.trim());
        }
        if let Some(rest) = trimmed.strip_prefix(&format!("{name} =")) {
            return parse_freq_value(rest.trim());
        }
    }
    None
}

fn parse_freq_value(raw: &str) -> Option<f64> {
    let s = raw.trim().trim_matches('\'').trim_matches('"').trim();
    if s.is_empty() || s == "0" || s == "None" || s == "null" {
        return None;
    }
    // Expression like 438.65e6 or 438650000
    let v: f64 = s.parse().ok()?;
    // Normalize Hz → MHz if value looks like Hz.
    if v > 1000.0 {
        Some(v / 1_000_000.0)
    } else {
        Some(v)
    }
}

pub struct Engine {
    pub config: Config,
    config_path: PathBuf,
    pub modules: ModuleBank,
    pub sessions: Arc<SessionManager>,
    pub safety: SafetyMonitor,
    pub time_sources: TimeSourceManager,
    pub logs: Arc<LogBuffer>,
    pub clock: Arc<dyn Clock>,
    plugins: Mutex<Vec<Box<dyn Plugin>>>,
    /// Optional hook: compile+run flowgraph. Returns process handle id / ok.
    pub flowgraph_runner: Option<Arc<dyn FlowgraphRunner>>,
    /// Battery plugin pushes readings here; drained in `tick`.
    battery_inbox: BatteryInbox,
}

pub trait FlowgraphRunner: Send + Sync {
    fn load(&self, path: &Path, module: ModuleId) -> Result<()>;
    fn unload(&self, module: ModuleId) -> Result<()>;
}

fn parse_role(s: &str) -> Result<Role> {
    match s.to_ascii_lowercase().as_str() {
        "admin" | "sysop" => Ok(Role::Admin),
        "user" => Ok(Role::User),
        other => Err(Error::msg(format!(
            "unknown role '{other}' (expected admin or user)"
        ))),
    }
}

impl Engine {
    pub fn new(config: Config, config_path: PathBuf, clock: Arc<dyn Clock>) -> Self {
        let logs = Arc::new(LogBuffer::new(clock.clone()));
        let max = config.modules.max;
        let safety = SafetyMonitor::new(
            config.pa.clone(),
            config.battery.clone(),
            clock.clone(),
            logs.clone(),
        );
        let time_sources = TimeSourceManager::new(logs.clone());
        let sessions = Arc::new(SessionManager::new());
        sessions.apply_users(config.users.iter().map(|u| User {
            callsign: u.callsign.trim().to_string(),
            role: u.role,
        }));
        Self {
            modules: ModuleBank::new(max),
            sessions,
            safety,
            time_sources,
            logs,
            clock,
            config,
            config_path,
            plugins: Mutex::new(Vec::new()),
            flowgraph_runner: None,
            battery_inbox: Arc::new(Mutex::new(None)),
        }
    }

    pub fn with_defaults() -> Self {
        Self::new(
            Config::default(),
            PathBuf::from(crate::config::DEFAULT_CONFIG_PATH),
            Arc::new(InstantClock),
        )
    }

    pub fn register_plugin(&self, mut plugin: Box<dyn Plugin>) -> Result<()> {
        let mut ctx = PluginContext {
            logs: self.logs.clone(),
            battery_inbox: Some(self.battery_inbox.clone()),
        };
        plugin.init(&mut ctx)?;
        self.logs
            .info(format!("Plugin registered: {}", plugin.name()));
        self.plugins.lock().push(plugin);
        Ok(())
    }

    pub fn emit(&self, event: &Event) {
        for p in self.plugins.lock().iter_mut() {
            if let Err(e) = p.on_event(event) {
                self.logs
                    .error(format!("plugin {} on_event: {e}", p.name()));
            }
        }
    }

    pub fn tick(&mut self) {
        {
            let mut ctx = PluginContext {
                logs: self.logs.clone(),
                battery_inbox: Some(self.battery_inbox.clone()),
            };
            for p in self.plugins.lock().iter_mut() {
                if let Err(e) = p.tick(&mut ctx) {
                    self.logs.error(format!("plugin {} tick: {e}", p.name()));
                }
            }
        }
        if let Some(state) = self.battery_inbox.lock().take() {
            for ev in self.safety.apply_battery_reading(state) {
                self.emit(&ev);
            }
        }
        let events = self.safety.tick_modules(&mut self.modules);
        for ev in &events {
            self.emit(ev);
        }
        if let Some(ev) = self.safety.tick_battery() {
            self.emit(&ev);
        }
        if let Some(ev) = self.time_sources.evaluate() {
            self.emit(&ev);
        }
    }

    pub fn handle_socket(&mut self, req: SocketRequest) -> SocketResponse {
        match req {
            SocketRequest::Ping => SocketResponse::Pong,
            SocketRequest::Login { callsign } => match self.sessions.login(&callsign) {
                Ok(s) => SocketResponse::Ok {
                    message: format!("logged in as {}", s.user.callsign),
                    session_id: Some(s.id),
                    user: Some(UserInfo::from(&s.user)),
                    data: None,
                },
                Err(e) => SocketResponse::Error {
                    message: e.to_string(),
                },
            },
            SocketRequest::Logout { session_id } => {
                self.sessions.logout(session_id);
                SocketResponse::Ok {
                    message: "logged out".into(),
                    session_id: None,
                    user: None,
                    data: None,
                }
            }
            SocketRequest::MapIdentity {
                session_id,
                external_id,
                callsign,
                role,
            } => {
                let Some(session) = self.sessions.get_session(session_id) else {
                    return SocketResponse::Error {
                        message: "invalid session".into(),
                    };
                };
                if !session.user.role.can_configure() {
                    return SocketResponse::Error {
                        message: "map_identity requires admin".into(),
                    };
                }
                self.sessions.add_user(User {
                    callsign: callsign.clone(),
                    role,
                });
                self.logs.info(format!(
                    "Mapped external identity {external_id} -> {callsign} ({role})"
                ));
                SocketResponse::Ok {
                    message: format!("mapped {external_id} to {callsign}"),
                    session_id: None,
                    user: Some(UserInfo { callsign, role }),
                    data: None,
                }
            }
            SocketRequest::Command { session_id, line } => {
                let Some(session) = self.sessions.get_session(session_id) else {
                    return SocketResponse::Error {
                        message: "invalid session".into(),
                    };
                };
                match self.execute(&session, &line) {
                    Ok(resp) => SocketResponse::from_plugin(resp),
                    Err(e) => SocketResponse::Error {
                        message: e.to_string(),
                    },
                }
            }
        }
    }

    pub fn execute(&mut self, session: &Session, line: &str) -> Result<PluginResponse> {
        let line = line.trim();
        if line.is_empty() {
            return Ok(PluginResponse::ok(""));
        }

        // Try plugins first for plugin-specific commands.
        let cmd = Command::Raw {
            line: line.to_string(),
        };
        let user = UserInfo::from(&session.user);
        {
            let mut plugins = self.plugins.lock();
            for p in plugins.iter_mut() {
                if let Some(resp) = p.handle_command(&cmd, &user)? {
                    return Ok(resp);
                }
            }
        }

        self.dispatch_builtin(session, line)
    }

    fn dispatch_builtin(&mut self, session: &Session, line: &str) -> Result<PluginResponse> {
        let parts: Vec<&str> = line.split_whitespace().collect();
        match parts.as_slice() {
            ["status"] => {
                SessionManager::require_role(session, Role::can_monitor, "status")?;
                let states = self.modules.all_states();
                let battery = self.safety.battery().clone();
                let time_source = self.time_sources.active();
                let sessions = self.sessions.list_sessions();
                let msg = format!(
                    "modules={} time_source={} sessions={} battery_v={:.2}V ac_fail={}",
                    states.len(),
                    time_source,
                    sessions.len(),
                    battery.battery_v,
                    battery.ac_fail
                );
                Ok(PluginResponse::ok(msg).with_data(serde_json::json!({
                    "modules": states,
                    "battery": battery,
                    "time_source": time_source,
                    "sessions": sessions,
                })))
            }
            ["users"] | ["sessions"] => {
                SessionManager::require_role(session, Role::can_monitor, "users")?;
                let users = self.sessions.list_users();
                let sessions = self.sessions.list_sessions();
                let text = users
                    .iter()
                    .map(|u| {
                        let active = sessions
                            .iter()
                            .filter(|s| s.user.callsign == u.callsign)
                            .count();
                        format!("{} ({}) sessions={}", u.callsign, u.role, active)
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                Ok(PluginResponse::ok(text).with_data(serde_json::json!({
                    "users": users,
                    "sessions": sessions,
                })))
            }
            ["logs"] => {
                SessionManager::require_role(session, Role::can_monitor, "logs")?;
                let entries = self.logs.entries();
                let text = entries
                    .iter()
                    .map(|e| format!("[{}] {}: {}", e.unix_secs, e.level, e.message))
                    .collect::<Vec<_>>()
                    .join("\n");
                let data: Vec<_> = entries
                    .iter()
                    .map(|e| {
                        serde_json::json!({
                            "unix_secs": e.unix_secs,
                            "level": e.level,
                            "message": e.message,
                        })
                    })
                    .collect();
                Ok(PluginResponse::ok(text).with_data(serde_json::json!({ "entries": data })))
            }
            ["reload"] | ["reload", "config"] => {
                SessionManager::require_role(session, Role::can_configure, "reload")?;
                self.reload_config()?;
                Ok(PluginResponse::ok("configuration reloaded"))
            }
            ["user", "add", callsign, role_s] => {
                SessionManager::require_role(session, Role::can_configure, "user add")?;
                let role = parse_role(role_s)?;
                let callsign = callsign.trim().to_string();
                if callsign.is_empty() || callsign.contains(char::is_whitespace) {
                    return Err(Error::msg("callsign must be a single non-empty token"));
                }
                self.sessions.add_user(User {
                    callsign: callsign.clone(),
                    role,
                });
                self.logs.info(format!(
                    "User {callsign} ({role}) added by {}",
                    session.user.callsign
                ));
                Ok(PluginResponse::ok(format!(
                    "added {callsign} ({role}); persist via [[users]] in config.toml for restarts"
                ))
                .with_data(serde_json::json!({
                    "callsign": callsign,
                    "role": role,
                })))
            }
            ["load", file, "module", mod_s] => {
                SessionManager::require_role(session, Role::can_load_flowgraph, "load")?;
                let module: ModuleId = mod_s
                    .parse()
                    .map_err(|_| Error::msg(format!("invalid module id: {mod_s}")))?;
                self.load_flowgraph(module, file)
            }
            ["module", mod_s, "power", watts_s] => {
                SessionManager::require_role(session, Role::can_set_power, "set power")?;
                let module: ModuleId = mod_s.parse().map_err(|_| Error::InvalidModule(0))?;
                let watts: f64 = watts_s
                    .parse()
                    .map_err(|_| Error::msg(format!("invalid power: {watts_s}")))?;
                self.sessions.with_config_write(|| {
                    self.modules.get_mut(module)?.set_power(watts)?;
                    self.logs.info(format!(
                        "Module {module} power set to {watts} W by {}",
                        session.user.callsign
                    ));
                    Ok(PluginResponse::ok(format!(
                        "Module {module} power set to {watts} W"
                    )))
                })
            }
            ["module", mod_s, "temp", temp_s] | ["module", mod_s, "pa-temp", temp_s] => {
                SessionManager::require_role(
                    session,
                    Role::can_set_temperature,
                    "set temperature",
                )?;
                let module: ModuleId = mod_s.parse().map_err(|_| Error::InvalidModule(0))?;
                let temp: f64 = temp_s
                    .parse()
                    .map_err(|_| Error::msg(format!("invalid temperature: {temp_s}")))?;
                self.set_pa_temp(module, temp, &session.user.callsign)
            }
            ["module", mod_s, "reset-tx"] => {
                SessionManager::require_role(session, Role::can_reset_tx, "reset-tx")?;
                let module: ModuleId = mod_s.parse().map_err(|_| Error::InvalidModule(0))?;
                self.reset_tx(module, &session.user.callsign)
            }
            ["battery", "temp", temp_s] => {
                SessionManager::require_role(session, Role::can_configure, "set battery")?;
                let temp: f64 = temp_s
                    .parse()
                    .map_err(|_| Error::msg(format!("invalid temperature: {temp_s}")))?;
                self.safety
                    .set_battery(temp, self.safety.battery().state.clone());
                Ok(PluginResponse::ok(format!(
                    "Battery temperature set to {temp} C"
                )))
            }
            ["battery", "state", state] => {
                SessionManager::require_role(session, Role::can_configure, "set battery")?;
                self.safety
                    .set_battery(self.safety.battery().temperature_c, (*state).to_string());
                Ok(PluginResponse::ok(format!("Battery state set to {state}")))
            }
            ["whoami"] => Ok(PluginResponse::ok(format!(
                "{} ({})",
                session.user.callsign, session.user.role
            ))),
            _ => Err(Error::msg(format!("unknown command: {line}"))),
        }
    }

    fn load_flowgraph(&mut self, module: ModuleId, file: &str) -> Result<PluginResponse> {
        let path = self.resolve_flowgraph_path(file)?;
        if !path.exists() {
            return Err(Error::InvalidFlowgraph(format!(
                "file not found: {}",
                path.display()
            )));
        }
        let content = std::fs::read_to_string(&path)
            .map_err(|e| Error::InvalidFlowgraph(format!("cannot read {}: {e}", path.display())))?;
        if !content.contains("rx_freq") && !content.contains("tx_freq") {
            return Err(Error::InvalidFlowgraph(
                "flowgraph must define rx_freq and/or tx_freq variables".into(),
            ));
        }
        let (rx, tx) = parse_grc_frequencies(&content);
        if rx.is_none() && tx.is_none() {
            return Err(Error::InvalidFlowgraph(
                "could not parse rx_freq/tx_freq from flowgraph".into(),
            ));
        }

        self.modules.check_tx_conflict(module, tx)?;

        let file_name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| file.to_string());

        if let Some(runner) = &self.flowgraph_runner {
            runner.load(&path, module)?;
        }

        let fg = LoadedFlowgraph {
            path: path.clone(),
            file_name: file_name.clone(),
            rx_freq_mhz: rx,
            tx_freq_mhz: tx,
        };

        self.sessions.with_config_write(|| -> Result<()> {
            self.modules.get_mut(module)?.set_flowgraph(fg.clone());
            Ok(())
        })?;

        let rx_s = rx
            .map(|f| format!("{f:.3} MHz"))
            .unwrap_or_else(|| "-".into());
        let tx_s = tx
            .map(|f| format!("{f:.3} MHz"))
            .unwrap_or_else(|| "-".into());
        let message = format!("Loaded {file_name} on module {module}\nRX {rx_s} | TX {tx_s}");
        self.logs.info(message.clone());
        let ev = Event::FlowgraphLoaded {
            module,
            file: file_name,
            rx_freq_mhz: rx,
            tx_freq_mhz: tx,
        };
        self.emit(&ev);
        Ok(PluginResponse::ok(message).with_data(serde_json::json!({
            "module": module,
            "rx_freq_mhz": rx,
            "tx_freq_mhz": tx,
            "path": path,
        })))
    }

    fn resolve_flowgraph_path(&self, file: &str) -> Result<PathBuf> {
        let p = PathBuf::from(file);
        if p.is_absolute() || p.exists() {
            return Ok(p);
        }
        let candidate = self.config.flowgraphs.dir.join(file);
        if candidate.exists() {
            return Ok(candidate);
        }
        // Also try as-is relative path
        Ok(p)
    }

    fn set_pa_temp(&mut self, module: ModuleId, temp: f64, by: &str) -> Result<PluginResponse> {
        self.modules.get_mut(module)?.set_pa_temp(temp)?;
        self.logs
            .info(format!("Module {module} PA temp set to {temp} C by {by}"));
        let (action, events) = self.safety.evaluate_pa(module, temp);
        for ev in &events {
            self.emit(ev);
        }
        if action == crate::safety::PaAction::Shutdown {
            self.modules.get_mut(module)?.shutdown_tx();
        }
        let state = self.modules.get(module)?.state().clone();
        Ok(PluginResponse::ok(format!(
            "Module {module} PA temperature {temp} C (tx_enabled={}, tx_shutdown={})",
            state.tx_enabled, state.tx_shutdown
        ))
        .with_data(serde_json::to_value(state)?))
    }

    fn reset_tx(&mut self, module: ModuleId, by: &str) -> Result<PluginResponse> {
        self.modules.get_mut(module)?.reset_tx();
        let ev = self.safety.on_tx_reset(module, by);
        self.emit(&ev);
        Ok(PluginResponse::ok(format!(
            "TX re-enabled on module {module}"
        )))
    }

    pub fn reload_config(&mut self) -> Result<()> {
        let cfg = if self.config_path.exists() {
            Config::load(&self.config_path)?
        } else {
            self.logs.warn(format!(
                "config path {} missing; keeping in-memory config",
                self.config_path.display()
            ));
            self.config.clone()
        };
        cfg.validate()?;
        self.safety
            .reload_thresholds(cfg.pa.clone(), cfg.battery.clone());
        self.sessions.apply_users(cfg.users.iter().map(|u| User {
            callsign: u.callsign.trim().to_string(),
            role: u.role,
        }));
        self.config = cfg;
        self.logs.info("Configuration reloaded");
        self.emit(&Event::ConfigReloaded);
        Ok(())
    }

    pub fn assert_tx_allowed(&self, module: ModuleId) -> Result<()> {
        let m = self.modules.get(module)?;
        if m.is_tx_shutdown() {
            return Err(Error::TxShutdown(module));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;
    use crate::module::MAX_POWER_W;
    use std::time::Duration;

    fn test_engine(dir: &Path) -> Engine {
        let mut cfg = Config::default();
        cfg.flowgraphs.dir = dir.to_path_buf();
        Engine::new(cfg, dir.join("config.toml"), Arc::new(ManualClock::new()))
    }

    fn admin_session(engine: &Engine) -> Session {
        engine.sessions.login("SYSOP").unwrap()
    }

    #[test]
    fn load_reports_frequencies() {
        let dir = tempfile::tempdir().unwrap();
        let grc = dir.path().join("nfm_70cm_rx.grc");
        std::fs::write(
            &grc,
            r#"
options:
  parameters:
    id: nfm_70cm_rx
blocks:
- name: rx_freq
  id: variable
  parameters:
    value: '438650000'
- name: tx_freq
  id: variable
  parameters:
    value: '0'
"#,
        )
        .unwrap();
        let mut engine = test_engine(dir.path());
        let session = admin_session(&engine);
        let resp = engine
            .execute(&session, "load nfm_70cm_rx.grc module 1")
            .unwrap();
        assert!(resp.ok);
        assert!(resp.message.contains("438.650 MHz"));
        assert!(resp.message.contains("module 1"));
    }

    #[test]
    fn users_lists_known_callsigns() {
        let dir = tempfile::tempdir().unwrap();
        let mut engine = test_engine(dir.path());
        let session = admin_session(&engine);
        let resp = engine.execute(&session, "users").unwrap();
        assert!(resp.ok);
        assert!(resp.message.contains("SYSOP"));
        let data = resp.data.expect("users data");
        assert!(data.get("users").and_then(|u| u.as_array()).is_some());
    }

    #[test]
    fn config_users_loaded_at_startup() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = Config::default();
        cfg.flowgraphs.dir = dir.path().to_path_buf();
        cfg.users.push(crate::config::UserConfig {
            callsign: "LA1XYZ".into(),
            role: Role::Admin,
        });
        let engine = Engine::new(
            cfg,
            dir.path().join("config.toml"),
            Arc::new(ManualClock::new()),
        );
        let session = engine.sessions.login("LA1XYZ").unwrap();
        assert_eq!(session.user.role, Role::Admin);
    }

    #[test]
    fn user_add_command_grants_login() {
        let dir = tempfile::tempdir().unwrap();
        let mut engine = test_engine(dir.path());
        let admin = admin_session(&engine);
        let resp = engine.execute(&admin, "user add LA9ABC admin").unwrap();
        assert!(resp.ok);
        let session = engine.sessions.login("LA9ABC").unwrap();
        assert_eq!(session.user.role, Role::Admin);
        let user = engine.sessions.login("N0CALL").unwrap();
        let err = engine.execute(&user, "user add LA0ZZZ user").unwrap_err();
        assert!(matches!(err, Error::PermissionDenied(_)));
    }

    #[test]
    fn reject_power_over_limit() {
        let dir = tempfile::tempdir().unwrap();
        let mut engine = test_engine(dir.path());
        let session = admin_session(&engine);
        let err = engine.execute(&session, "module 1 power 4").unwrap_err();
        assert!(matches!(err, Error::PowerLimit { .. }));
        assert!(err.to_string().contains("3.5"));
    }

    #[test]
    fn safety_alarm_shutdown_reset() {
        let dir = tempfile::tempdir().unwrap();
        let mut engine = test_engine(dir.path());
        let session = admin_session(&engine);

        engine.execute(&session, "module 1 pa-temp 45").unwrap();
        assert!(!engine.logs.messages_containing("alarm").is_empty());

        engine.execute(&session, "module 1 pa-temp 50").unwrap();
        assert!(engine.modules.get(1).unwrap().is_tx_shutdown());
        assert!(engine.assert_tx_allowed(1).is_err());

        // Stays off even if cooled
        engine.execute(&session, "module 1 pa-temp 30").unwrap();
        assert!(engine.modules.get(1).unwrap().is_tx_shutdown());

        engine.execute(&session, "module 1 reset-tx").unwrap();
        assert!(!engine.modules.get(1).unwrap().is_tx_shutdown());
        assert!(!engine.logs.messages_containing("TX reset").is_empty());
    }

    #[test]
    fn frequency_conflict_rejected() {
        let dir = tempfile::tempdir().unwrap();
        for (name, tx) in [("a.grc", "145000000"), ("b.grc", "145000000")] {
            std::fs::write(
                dir.path().join(name),
                format!(
                    r#"
blocks:
- name: rx_freq
  id: variable
  parameters:
    value: '0'
- name: tx_freq
  id: variable
  parameters:
    value: '{tx}'
"#
                ),
            )
            .unwrap();
        }
        let mut engine = test_engine(dir.path());
        let session = admin_session(&engine);
        engine.execute(&session, "load a.grc module 1").unwrap();
        let err = engine.execute(&session, "load b.grc module 2").unwrap_err();
        assert!(matches!(err, Error::FrequencyConflict { .. }));
    }

    #[test]
    fn user_cannot_reset_tx() {
        let dir = tempfile::tempdir().unwrap();
        let mut engine = test_engine(dir.path());
        let admin = admin_session(&engine);
        engine.execute(&admin, "module 1 pa-temp 50").unwrap();
        let user = engine.sessions.login("N0CALL").unwrap();
        let err = engine.execute(&user, "module 1 reset-tx").unwrap_err();
        assert!(matches!(err, Error::PermissionDenied(_)));
    }

    #[test]
    fn parse_freq_hz_and_mhz() {
        let (rx, tx) = parse_grc_frequencies(
            r#"
- name: rx_freq
  id: variable
  parameters:
    value: '145600000'
- name: tx_freq
  id: variable
  parameters:
    value: '145.0'
"#,
        );
        assert!((rx.unwrap() - 145.6).abs() < 0.01);
        assert!((tx.unwrap() - 145.0).abs() < 0.01);
    }

    #[test]
    fn max_power_constant() {
        assert_eq!(MAX_POWER_W, 3.5);
    }

    #[test]
    fn periodic_pa_log_with_manual_clock() {
        let dir = tempfile::tempdir().unwrap();
        let clock = Arc::new(ManualClock::new());
        let mut cfg = Config::default();
        cfg.flowgraphs.dir = dir.path().to_path_buf();
        let mut engine = Engine::new(cfg, dir.path().join("c.toml"), clock.clone());
        let session = admin_session(&engine);
        engine.execute(&session, "module 1 pa-temp 25").unwrap();
        let n1 = engine.logs.messages_containing("periodic").len();
        engine.execute(&session, "module 1 pa-temp 25").unwrap();
        assert_eq!(engine.logs.messages_containing("periodic").len(), n1);
        clock.advance(Duration::from_secs(1800));
        engine.execute(&session, "module 1 pa-temp 25").unwrap();
        assert_eq!(engine.logs.messages_containing("periodic").len(), n1 + 1);
    }
}
