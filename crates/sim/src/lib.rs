//! Simulation helpers: build an in-process engine with simulated plugins.

use repeater_battery::BatteryPlugin;
use repeater_core::clock::{Clock, ManualClock};
use repeater_core::config::Config;
use repeater_core::engine::Engine;
use repeater_core::error::Result;
use repeater_core::time_source::{TimeSource, TimeSourceKind, ToggleTimeSource};
use repeater_fpga::FpgaPlugin;
use repeater_gnss::{GnssPlugin, GnssTimeSource};
use repeater_gnuradio::{AudioRelay, GnuRadioPlugin, GnuRadioRunner};
use repeater_timeserver::{TimeserverPlugin, TimeserverTimeSource};
use std::path::PathBuf;
use std::sync::Arc;

pub struct SimHarness {
    pub engine: Engine,
    pub clock: Arc<ManualClock>,
    pub relay: Arc<AudioRelay>,
    pub gnss: Arc<ToggleTimeSource>,
    pub remote_gnss: Arc<ToggleTimeSource>,
    pub timeserver: Arc<ToggleTimeSource>,
    pub flowgraph_dir: PathBuf,
}

struct ArcSource(Arc<ToggleTimeSource>);

impl TimeSource for ArcSource {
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

impl SimHarness {
    pub fn new(flowgraph_dir: PathBuf) -> Result<Self> {
        let clock = Arc::new(ManualClock::new());
        Self::with_clock(flowgraph_dir, clock)
    }

    pub fn with_clock(flowgraph_dir: PathBuf, clock: Arc<ManualClock>) -> Result<Self> {
        let mut cfg = Config::default();
        cfg.flowgraphs.dir = flowgraph_dir.clone();
        let config_path = flowgraph_dir.join("config.toml");

        let mut engine = Engine::new(cfg, config_path, clock.clone() as Arc<dyn Clock>);

        let gnss_plugin = GnssPlugin::new(true);
        let gnss = gnss_plugin.time_source();
        engine
            .time_sources
            .register(Box::new(GnssTimeSource(gnss.clone())));
        engine.register_plugin(Box::new(gnss_plugin))?;

        let remote_gnss = Arc::new(ToggleTimeSource::new(
            TimeSourceKind::RemoteGnss,
            false,
            "linked remote repeater GNSS",
        ));
        engine
            .time_sources
            .register(Box::new(ArcSource(remote_gnss.clone())));

        let ts_plugin = TimeserverPlugin::new(true);
        let timeserver = ts_plugin.time_source();
        engine
            .time_sources
            .register(Box::new(TimeserverTimeSource(timeserver.clone())));
        engine.register_plugin(Box::new(ts_plugin))?;

        let runner = Arc::new(GnuRadioRunner::new(
            flowgraph_dir.join(".gr-out"),
            true, // dry-run in unit/sim harness; integration may override
        ));
        let relay = Arc::new(AudioRelay::new());
        let gr = GnuRadioPlugin::new(runner.clone(), relay.clone());
        engine.flowgraph_runner = Some(runner);
        engine.register_plugin(Box::new(gr))?;

        // Optional Verilator FPGA bridge (REPEATER_FPGA_SOCK or /tmp/repeater-fpga.sock)
        let fpga = FpgaPlugin::with_env();
        let require_fpga = std::env::var("REPEATER_REQUIRE_FPGA").ok().as_deref() == Some("1");
        match engine.register_plugin(Box::new(fpga)) {
            Ok(()) => {}
            Err(e) if require_fpga => {
                return Err(repeater_core::error::Error::Plugin(format!(
                    "FPGA plugin required but failed to register: {e}"
                )));
            }
            Err(e) => tracing::warn!("fpga plugin not active: {e}"),
        }

        let battery = BatteryPlugin::new(engine.config.battery.clone(), true);
        engine.register_plugin(Box::new(battery))?;

        engine.tick();

        Ok(Self {
            engine,
            clock,
            relay,
            gnss,
            remote_gnss,
            timeserver,
            flowgraph_dir,
        })
    }

    pub fn admin_line(&mut self, line: &str) -> Result<String> {
        let session = self.engine.sessions.login("SYSOP")?;
        let resp = self.engine.execute(&session, line)?;
        if resp.ok {
            Ok(resp.message)
        } else {
            Err(repeater_core::error::Error::msg(resp.message))
        }
    }
}

/// Resolve path to tests/flowgraphs relative to crate or workspace.
pub fn default_flowgraph_dir() -> PathBuf {
    let candidates = [
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/flowgraphs"),
        PathBuf::from("tests/flowgraphs"),
        PathBuf::from("../tests/flowgraphs"),
        PathBuf::from("../../tests/flowgraphs"),
    ];
    for c in candidates {
        if c.exists() {
            return c.canonicalize().unwrap_or(c);
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/flowgraphs")
}
