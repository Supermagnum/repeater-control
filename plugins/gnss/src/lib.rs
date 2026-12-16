//! GNSS time source plugin.
//!
//! Production build talks to gpsd; with feature `sim`, availability is toggled
//! in-process for tests and the simulation environment.

use repeater_core::error::Result;
use repeater_core::event::Event;
use repeater_core::plugin::{Command, Plugin, PluginContext, PluginResponse, UserInfo};
use repeater_core::time_source::{TimeSource, TimeSourceKind, ToggleTimeSource};
use std::sync::Arc;

pub struct GnssPlugin {
    source: Arc<ToggleTimeSource>,
    sim: bool,
}

impl GnssPlugin {
    pub fn new(sim: bool) -> Self {
        Self {
            source: Arc::new(ToggleTimeSource::new(
                TimeSourceKind::Gnss,
                sim, // in sim, start available; in prod, wait for gpsd
                if sim { "simulated GNSS" } else { "gpsd" },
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

impl Plugin for GnssPlugin {
    fn name(&self) -> &str {
        "gnss"
    }

    fn init(&mut self, ctx: &mut PluginContext) -> Result<()> {
        ctx.logs
            .info(format!("gnss plugin init (sim={})", self.sim));
        Ok(())
    }

    fn handle_command(&mut self, cmd: &Command, user: &UserInfo) -> Result<Option<PluginResponse>> {
        match cmd {
            Command::Raw { line } => {
                let parts: Vec<&str> = line.split_whitespace().collect();
                match parts.as_slice() {
                    ["gnss", "status"] => {
                        let available = self.source.is_available();
                        Ok(Some(
                            PluginResponse::ok(format!(
                                "gnss available={} sim={}",
                                available, self.sim
                            ))
                            .with_data(serde_json::json!({
                                "available": available,
                                "sim": self.sim,
                                "kind": "gnss",
                            })),
                        ))
                    }
                    ["gnss", "set", "available", v] if self.sim && user.role.can_configure() => {
                        let avail = matches!(*v, "1" | "true" | "on" | "yes");
                        self.set_available(avail);
                        Ok(Some(PluginResponse::ok(format!("gnss available={avail}"))))
                    }
                    _ => Ok(None),
                }
            }
            Command::Plugin { name, action, args } if name == "gnss" => {
                if action == "set_available" && self.sim {
                    let avail = args
                        .get("available")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    self.set_available(avail);
                    Ok(Some(PluginResponse::ok(format!("gnss available={avail}"))))
                } else {
                    Ok(None)
                }
            }
            _ => Ok(None),
        }
    }

    fn on_event(&mut self, event: &Event) -> Result<()> {
        let _ = event;
        Ok(())
    }
}

/// Wrapper so `TimeSourceManager` can own a clone handle.
pub struct GnssTimeSource(pub Arc<ToggleTimeSource>);

impl TimeSource for GnssTimeSource {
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
