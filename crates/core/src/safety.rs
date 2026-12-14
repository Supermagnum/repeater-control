//! PA temperature monitoring and battery interval logging.

use crate::clock::Clock;
use crate::config::{BatteryConfig, PaConfig};
use crate::event::Event;
use crate::log_buffer::LogBuffer;
use crate::module::{ModuleBank, ModuleId};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaAction {
    None,
    /// Temperature crossed or is at/above alarm threshold.
    Alarm,
    /// Temperature crossed or is at/above shutdown threshold; TX must stop.
    Shutdown,
}

#[derive(Debug, Clone, Default)]
struct ModuleTempTracker {
    last_below_alarm_log: Option<Instant>,
    alarm_active: bool,
    shutdown_active: bool,
}

/// Mean Well DRS-240 battery / PSU telemetry held by SafetyMonitor.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BatteryState {
    /// Battery temperature (C); also used by `battery temp` admin command.
    pub temperature_c: f64,
    /// Human-readable summary state (`nominal`, `charging`, …).
    pub state: String,
    pub battery_v: f64,
    /// Signed battery current (A): positive = charge, negative = discharge.
    pub battery_i: f64,
    pub internal_temp_c: f64,
    pub input_v: f64,
    pub output_v: f64,
    pub output_i: f64,
    pub fault_status: u16,
    pub charge_status: u16,
    pub system_status: u16,
    pub charging: bool,
    pub discharging: bool,
    pub on_battery: bool,
    pub ac_fail: bool,
    /// Self-learned usable capacity (Ah); coulomb-count + voltage learning.
    pub usable_ah: f64,
    /// Estimated remaining capacity (% of `usable_ah`).
    pub capacity_remaining_pct: f64,
    /// Number of full charge/discharge learning updates applied.
    pub learn_cycles: u32,
}

impl Default for BatteryState {
    fn default() -> Self {
        Self {
            temperature_c: 20.0,
            state: "nominal".into(),
            battery_v: 24.0,
            battery_i: 0.0,
            internal_temp_c: 25.0,
            input_v: 230.0,
            output_v: 24.0,
            output_i: 0.0,
            fault_status: 0,
            charge_status: 0,
            system_status: 0,
            charging: false,
            discharging: false,
            on_battery: false,
            ac_fail: false,
            usable_ah: 20.0,
            capacity_remaining_pct: 100.0,
            learn_cycles: 0,
        }
    }
}

impl BatteryState {
    /// FAULT_STATUS 0x0040 bit 5 = AC_FAIL.
    pub const FAULT_AC_FAIL: u16 = 1 << 5;
    /// CHG_STATUS 0x00B8 high byte bit 3 = BTNC (no battery detected).
    pub const CHG_BTNC: u16 = 1 << (8 + 3);
    /// CHG_STATUS 0x00B8 low byte bit 7 = DCM (discharging).
    pub const CHG_DCM: u16 = 1 << 7;
    /// SYSTEM_STATUS 0x00C3 low byte bit 7 = CHG/UPS (UPS / on-battery mode).
    pub const SYS_UPS: u16 = 1 << 7;

    pub fn derive_flags(mut self) -> Self {
        self.ac_fail = self.fault_status & Self::FAULT_AC_FAIL != 0;
        let dcm = self.charge_status & Self::CHG_DCM != 0;
        self.discharging = dcm || self.battery_i < -0.01;
        self.charging = !dcm && self.battery_i > 0.01;
        self.on_battery =
            self.ac_fail || (self.system_status & Self::SYS_UPS != 0) || self.discharging;
        if self.state.is_empty() || self.state == "nominal" {
            self.state = if self.ac_fail {
                "ac_fail".into()
            } else if self.discharging {
                "discharging".into()
            } else if self.charging {
                "charging".into()
            } else {
                "nominal".into()
            };
        }
        self
    }

    pub fn battery_low_flag(&self) -> bool {
        self.charge_status & Self::CHG_BTNC != 0
    }
}

/// Evaluates PA thresholds and periodic battery / cool-PA logging.
pub struct SafetyMonitor {
    pa: PaConfig,
    battery_cfg: BatteryConfig,
    trackers: HashMap<ModuleId, ModuleTempTracker>,
    battery: BatteryState,
    last_battery_log: Option<Instant>,
    prev_ac_fail: bool,
    prev_battery_low: bool,
    clock: Arc<dyn Clock>,
    logs: Arc<LogBuffer>,
    log_interval: Duration,
}

impl SafetyMonitor {
    pub fn new(
        pa: PaConfig,
        battery_cfg: BatteryConfig,
        clock: Arc<dyn Clock>,
        logs: Arc<LogBuffer>,
    ) -> Self {
        let log_interval = Duration::from_secs(battery_cfg.log_interval_secs);
        Self {
            pa,
            battery_cfg,
            trackers: HashMap::new(),
            battery: BatteryState::default(),
            last_battery_log: None,
            prev_ac_fail: false,
            prev_battery_low: false,
            clock,
            logs,
            log_interval,
        }
    }

    pub fn reload_thresholds(&mut self, pa: PaConfig, battery_cfg: BatteryConfig) {
        self.pa = pa;
        self.battery_cfg = battery_cfg;
        self.log_interval = Duration::from_secs(self.battery_cfg.log_interval_secs);
    }

    pub fn battery_config(&self) -> &BatteryConfig {
        &self.battery_cfg
    }

    /// Update temperature and summary string (sim admin `battery temp` / `battery state`).
    pub fn set_battery(&mut self, temperature_c: f64, state: impl Into<String>) {
        self.battery.temperature_c = temperature_c;
        self.battery.state = state.into();
    }

    /// Apply a full telemetry sample from the battery plugin; returns edge events.
    pub fn apply_battery_reading(&mut self, state: BatteryState) -> Vec<Event> {
        let state = state.derive_flags();
        let mut events = Vec::new();

        if state.ac_fail && !self.prev_ac_fail {
            self.logs.alarm("AC fail detected on DRS PSU");
            events.push(Event::AcFail);
        } else if !state.ac_fail && self.prev_ac_fail {
            self.logs.info("AC restored on DRS PSU");
            events.push(Event::AcRestored);
        }
        self.prev_ac_fail = state.ac_fail;

        let low = state.battery_low_flag();
        if low && !self.prev_battery_low {
            self.logs
                .alarm("Battery low / not detected (CHG_STATUS BTNC)");
            events.push(Event::BatteryLow);
        }
        self.prev_battery_low = low;

        self.battery = state;
        events
    }

    pub fn battery(&self) -> &BatteryState {
        &self.battery
    }

    pub fn pa_config(&self) -> &PaConfig {
        &self.pa
    }

    /// Evaluate one module's PA temperature. Returns the action to take.
    pub fn evaluate_pa(&mut self, module: ModuleId, temp_c: f64) -> (PaAction, Vec<Event>) {
        let tracker = self.trackers.entry(module).or_default();
        let mut events = Vec::new();

        if temp_c >= self.pa.shutdown_c {
            if !tracker.shutdown_active {
                tracker.shutdown_active = true;
                tracker.alarm_active = true;
                self.logs.alarm(format!(
                    "PA module {module}: {temp_c:.1} C >= shutdown threshold {:.1} C; TX shut down",
                    self.pa.shutdown_c
                ));
                events.push(Event::PaShutdown {
                    module,
                    temperature_c: temp_c,
                });
                return (PaAction::Shutdown, events);
            }
            return (PaAction::Shutdown, events);
        }

        if tracker.shutdown_active && temp_c < self.pa.shutdown_c {
            tracker.shutdown_active = false;
        }

        if temp_c >= self.pa.alarm_c {
            if !tracker.alarm_active {
                tracker.alarm_active = true;
                self.logs.alarm(format!(
                    "PA module {module}: {temp_c:.1} C >= alarm threshold {:.1} C",
                    self.pa.alarm_c
                ));
                events.push(Event::PaAlarm {
                    module,
                    temperature_c: temp_c,
                });
            }
            return (PaAction::Alarm, events);
        }

        tracker.alarm_active = false;
        let now = self.clock.now();
        let should_log = match tracker.last_below_alarm_log {
            None => true,
            Some(prev) => now.duration_since(prev) >= self.log_interval,
        };
        if should_log {
            tracker.last_below_alarm_log = Some(now);
            self.logs.info(format!(
                "PA module {module}: {temp_c:.1} C (periodic log, below alarm)"
            ));
        }
        (PaAction::None, events)
    }

    /// Clear alarm/shutdown tracking after an admin TX reset.
    pub fn on_tx_reset(&mut self, module: ModuleId, by: &str) -> Event {
        if let Some(t) = self.trackers.get_mut(&module) {
            t.shutdown_active = false;
            t.alarm_active = false;
        }
        self.logs
            .info(format!("TX reset on module {module} by {by}"));
        Event::PaReset {
            module,
            by: by.to_string(),
        }
    }

    /// Log battery state every log_interval.
    pub fn tick_battery(&mut self) -> Option<Event> {
        let now = self.clock.now();
        let should_log = match self.last_battery_log {
            None => true,
            Some(prev) => now.duration_since(prev) >= self.log_interval,
        };
        if !should_log {
            return None;
        }
        self.last_battery_log = Some(now);
        let b = &self.battery;
        let msg = format!(
            "Battery: {:.1} C, state={}, Vbat={:.2} V, Ibat={:.2} A, Vin={:.1} V, Vout={:.2} V, Iout={:.2} A, on_battery={}, ac_fail={}, usable_ah={:.2}, soc={:.1}%",
            b.temperature_c,
            b.state,
            b.battery_v,
            b.battery_i,
            b.input_v,
            b.output_v,
            b.output_i,
            b.on_battery,
            b.ac_fail,
            b.usable_ah,
            b.capacity_remaining_pct
        );
        self.logs.info(msg);
        Some(Event::BatteryLog {
            temperature_c: b.temperature_c,
            state: b.state.clone(),
            battery_v: b.battery_v,
            battery_i: b.battery_i,
            internal_temp_c: b.internal_temp_c,
            input_v: b.input_v,
            output_v: b.output_v,
            output_i: b.output_i,
            fault_status: b.fault_status,
            charge_status: b.charge_status,
            system_status: b.system_status,
            charging: b.charging,
            discharging: b.discharging,
            on_battery: b.on_battery,
            ac_fail: b.ac_fail,
            usable_ah: b.usable_ah,
            capacity_remaining_pct: b.capacity_remaining_pct,
            learn_cycles: b.learn_cycles,
        })
    }

    /// Evaluate all modules in the bank; apply TX shutdowns as needed.
    pub fn tick_modules(&mut self, bank: &mut ModuleBank) -> Vec<Event> {
        let mut all = Vec::new();
        let ids: Vec<_> = bank.all_states().into_iter().map(|s| s.id).collect();
        for id in ids {
            let temp = bank.get(id).map(|m| m.state().pa_temp_c).unwrap_or(25.0);
            let (action, events) = self.evaluate_pa(id, temp);
            all.extend(events);
            if action == PaAction::Shutdown {
                if let Ok(m) = bank.get_mut(id) {
                    if !m.is_tx_shutdown() {
                        m.shutdown_tx();
                    }
                }
            }
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;
    use crate::config::PaConfig;

    fn setup() -> (SafetyMonitor, Arc<ManualClock>, Arc<LogBuffer>) {
        let clock = Arc::new(ManualClock::new());
        let logs = Arc::new(LogBuffer::new(clock.clone()));
        let mon = SafetyMonitor::new(
            PaConfig::default(),
            BatteryConfig::default(),
            clock.clone(),
            logs.clone(),
        );
        (mon, clock, logs)
    }

    #[test]
    fn alarm_at_45() {
        let (mut mon, _, logs) = setup();
        let (action, events) = mon.evaluate_pa(1, 45.0);
        assert_eq!(action, PaAction::Alarm);
        assert!(matches!(events[0], Event::PaAlarm { .. }));
        assert!(!logs.messages_containing("alarm").is_empty());
    }

    #[test]
    fn shutdown_at_50() {
        let (mut mon, _, logs) = setup();
        let (action, _) = mon.evaluate_pa(1, 50.0);
        assert_eq!(action, PaAction::Shutdown);
        assert!(!logs.messages_containing("shutdown").is_empty());
    }

    #[test]
    fn below_alarm_logs_every_30_min() {
        let (mut mon, clock, logs) = setup();
        let _ = mon.evaluate_pa(1, 30.0);
        assert_eq!(logs.messages_containing("periodic").len(), 1);
        let _ = mon.evaluate_pa(1, 30.0);
        assert_eq!(logs.messages_containing("periodic").len(), 1);
        clock.advance(Duration::from_secs(30 * 60));
        let _ = mon.evaluate_pa(1, 30.0);
        assert_eq!(logs.messages_containing("periodic").len(), 2);
    }

    #[test]
    fn battery_logs_every_30_min() {
        let (mut mon, clock, logs) = setup();
        assert!(mon.tick_battery().is_some());
        assert_eq!(logs.messages_containing("Battery").len(), 1);
        assert!(mon.tick_battery().is_none());
        clock.advance(Duration::from_secs(30 * 60));
        assert!(mon.tick_battery().is_some());
        assert_eq!(logs.messages_containing("Battery").len(), 2);
    }

    #[test]
    fn ac_fail_and_restore_events() {
        let (mut mon, _, _) = setup();
        let mut s = BatteryState {
            fault_status: BatteryState::FAULT_AC_FAIL,
            ..Default::default()
        };
        let ev = mon.apply_battery_reading(s.clone());
        assert!(ev.iter().any(|e| matches!(e, Event::AcFail)));
        s.fault_status = 0;
        let ev = mon.apply_battery_reading(s);
        assert!(ev.iter().any(|e| matches!(e, Event::AcRestored)));
    }

    #[test]
    fn battery_low_from_btnc() {
        let (mut mon, _, _) = setup();
        let s = BatteryState {
            charge_status: BatteryState::CHG_BTNC,
            ..Default::default()
        };
        let ev = mon.apply_battery_reading(s);
        assert!(ev.iter().any(|e| matches!(e, Event::BatteryLow)));
    }
}
