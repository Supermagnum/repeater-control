//! System-wide events delivered to plugins.

use crate::module::ModuleId;
use crate::time_source::TimeSourceKind;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    PaAlarm {
        module: ModuleId,
        temperature_c: f64,
    },
    PaShutdown {
        module: ModuleId,
        temperature_c: f64,
    },
    PaReset {
        module: ModuleId,
        by: String,
    },
    TimeSourceSwitch {
        from: TimeSourceKind,
        to: TimeSourceKind,
        reason: String,
    },
    FlowgraphLoaded {
        module: ModuleId,
        file: String,
        rx_freq_mhz: Option<f64>,
        tx_freq_mhz: Option<f64>,
    },
    ConfigReloaded,
    BatteryLog {
        temperature_c: f64,
        state: String,
        battery_v: f64,
        battery_i: f64,
        internal_temp_c: f64,
        input_v: f64,
        output_v: f64,
        output_i: f64,
        fault_status: u16,
        charge_status: u16,
        system_status: u16,
        charging: bool,
        discharging: bool,
        on_battery: bool,
        ac_fail: bool,
        usable_ah: f64,
        capacity_remaining_pct: f64,
        learn_cycles: u32,
    },
    AcFail,
    AcRestored,
    BatteryLow,
}
