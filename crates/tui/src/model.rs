//! Snapshot types filled by the background poller (or demo data).

use repeater_core::module::ModuleState;
use repeater_core::safety::BatteryState;
use serde::Deserialize;

#[derive(Debug, Clone, Default)]
pub struct StatusSnapshot {
    pub modules: Vec<ModuleState>,
    pub battery: BatteryState,
    pub time_source: String,
    pub gnss_available: Option<bool>,
    pub timeserver_available: Option<bool>,
    pub users: Vec<UserRow>,
    pub sessions: Vec<SessionRow>,
    pub logs: Vec<LogRow>,
    pub connected: bool,
    pub last_error: Option<String>,
    pub swr_history: Vec<f64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UserRow {
    pub callsign: String,
    pub role: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SessionRow {
    pub callsign: String,
    pub role: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LogRow {
    pub unix_secs: u64,
    pub level: String,
    pub message: String,
}

impl StatusSnapshot {
    /// Sample data used by `--demo` and screenshot rendering.
    pub fn demo() -> Self {
        let mut m1 = ModuleState::new(1);
        m1.power_w = 2.5;
        m1.pa_temp_c = 38.2;
        m1.forward_power_w = 2.5;
        m1.reflected_power_w = 0.08;
        m1.swr = 1.18;
        m1.mode = "nfm".into();
        m1.flowgraph = Some(repeater_core::module::LoadedFlowgraph {
            path: "tests/flowgraphs/nfm_2m.grc".into(),
            file_name: "nfm_2m.grc".into(),
            rx_freq_mhz: Some(145.600),
            tx_freq_mhz: Some(145.000),
        });

        let mut m2 = ModuleState::new(2);
        m2.power_w = 1.0;
        m2.pa_temp_c = 31.5;
        m2.forward_power_w = 1.0;
        m2.reflected_power_w = 0.02;
        m2.swr = 1.05;
        m2.mode = "m17".into();
        m2.flowgraph = Some(repeater_core::module::LoadedFlowgraph {
            path: "tests/flowgraphs/m17/m17_2m_rx.grc".into(),
            file_name: "m17_2m_rx.grc".into(),
            rx_freq_mhz: Some(145.875),
            tx_freq_mhz: Some(145.275),
        });

        let battery = BatteryState {
            battery_v: 26.4,
            battery_i: 0.35,
            temperature_c: 22.0,
            charging: true,
            state: "charging".into(),
            capacity_remaining_pct: 87.5,
            usable_ah: 18.2,
            ..BatteryState::default()
        };

        let swr_history = vec![
            1.12, 1.15, 1.18, 1.14, 1.16, 1.19, 1.17, 1.18, 1.20, 1.18, 1.16, 1.15, 1.18, 1.21,
            1.19, 1.17, 1.18, 1.16, 1.15, 1.18,
        ];

        Self {
            modules: vec![m1, m2],
            battery,
            time_source: "gnss".into(),
            gnss_available: Some(true),
            timeserver_available: Some(false),
            users: vec![
                UserRow {
                    callsign: "SYSOP".into(),
                    role: "admin".into(),
                },
                UserRow {
                    callsign: "N0CALL".into(),
                    role: "user".into(),
                },
            ],
            sessions: vec![SessionRow {
                callsign: "SYSOP".into(),
                role: "admin".into(),
            }],
            logs: vec![
                LogRow {
                    unix_secs: 1_700_000_100,
                    level: "INFO".into(),
                    message: "Plugin registered: gnss".into(),
                },
                LogRow {
                    unix_secs: 1_700_000_110,
                    level: "INFO".into(),
                    message: "Loaded nfm_2m.grc on module 1".into(),
                },
                LogRow {
                    unix_secs: 1_700_000_120,
                    level: "INFO".into(),
                    message: "time source: none -> gnss (available)".into(),
                },
                LogRow {
                    unix_secs: 1_700_000_200,
                    level: "INFO".into(),
                    message: "Module 1 PA temp 38.2 C".into(),
                },
            ],
            connected: true,
            last_error: None,
            swr_history,
        }
    }
}
