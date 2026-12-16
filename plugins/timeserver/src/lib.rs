//! NTS/NTP time source via chrony (simulated toggle in sim builds).

use repeater_core::error::Result;
use repeater_core::plugin::{Command, Plugin, PluginContext, PluginResponse, UserInfo};
use repeater_core::time_source::{TimeSource, TimeSourceKind, ToggleTimeSource};
use std::sync::Arc;

pub struct TimeserverPlugin {
    source: Arc<ToggleTimeSource>,
    sim: bool,
}

impl TimeserverPlugin {
    pub fn new(sim: bool) -> Self {
        // Chrony is typically available as a last-resort source.
        Self {
            source: Arc::new(ToggleTimeSource::new(
                TimeSourceKind::Timeserver,
                true,
                if sim { "simulated chrony" } else { "chrony" },
            )),
            sim,
        }
    }

    pub fn time_source(&self) -> Arc<ToggleTimeSource> {
        self.source.clone()
    }

    pub fn set_available(&self, v: bool) {
        self.source.set_available(v);
    }
}

impl Plugin for TimeserverPlugin {
    fn name(&self) -> &str {
        "timeserver"
    }

    fn init(&mut self, ctx: &mut PluginContext) -> Result<()> {
        ctx.logs
            .info(format!("timeserver plugin init (sim={})", self.sim));
        Ok(())
    }

    fn handle_command(&mut self, cmd: &Command, user: &UserInfo) -> Result<Option<PluginResponse>> {
        match cmd {
            Command::Raw { line } => {
                let parts: Vec<&str> = line.split_whitespace().collect();
                match parts.as_slice() {
                    ["timeserver", "status"] | ["ntp", "status"] => {
                        let available = self.source.is_available();
                        Ok(Some(
                            PluginResponse::ok(format!(
                                "timeserver available={} sim={}",
                                available, self.sim
                            ))
                            .with_data(serde_json::json!({
                                "available": available,
                                "sim": self.sim,
                                "kind": "timeserver",
                            })),
                        ))
                    }
                    ["timeserver", "set", "available", v]
                        if self.sim && user.role.can_configure() =>
                    {
                        let avail = matches!(*v, "1" | "true" | "on" | "yes");
                        self.set_available(avail);
                        Ok(Some(PluginResponse::ok(format!(
                            "timeserver available={avail}"
                        ))))
                    }
                    _ => Ok(None),
                }
            }
            _ => Ok(None),
        }
    }
}

pub struct TimeserverTimeSource(pub Arc<ToggleTimeSource>);

impl TimeSource for TimeserverTimeSource {
    fn kind(&self) -> TimeSourceKind {
        self.0.kind()
    }

    fn is_available(&self) -> bool {
        self.0.is_available()
    }

    fn description(&self) -> &str {
        self.0.description()
    }
}
