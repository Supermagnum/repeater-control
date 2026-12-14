//! PA temperature monitoring and battery interval logging.

use crate::clock::Clock;
use crate::config::{BatteryConfig, PaConfig};
use crate::event::Event;
use crate::log_buffer::LogBuffer;
use crate::module::{ModuleBank, ModuleId};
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

#[derive(Debug, Clone)]
pub struct BatteryState {
    pub temperature_c: f64,
    pub state: String,
}

impl Default for BatteryState {
    fn default() -> Self {
        Self {
            temperature_c: 20.0,
            state: "nominal".into(),
        }
    }
}

/// Evaluates PA thresholds and periodic battery / cool-PA logging.
pub struct SafetyMonitor {
    pa: PaConfig,
    battery_cfg: BatteryConfig,
    trackers: HashMap<ModuleId, ModuleTempTracker>,
    battery: BatteryState,
    last_battery_log: Option<Instant>,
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

    pub fn set_battery(&mut self, temperature_c: f64, state: impl Into<String>) {
        self.battery.temperature_c = temperature_c;
        self.battery.state = state.into();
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

        // Cooled below shutdown; keep TX off until manual reset, but clear shutdown flag tracking
        // so a later rise can re-trigger. The module's tx_shutdown latch stays until reset_tx.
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

        // Below alarm: clear alarm latch and log every 30 minutes only.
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
        let msg = format!(
            "Battery: {:.1} C, state={}",
            self.battery.temperature_c, self.battery.state
        );
        self.logs.info(msg);
        Some(Event::BatteryLog {
            temperature_c: self.battery.temperature_c,
            state: self.battery.state.clone(),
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
}
