//! Time source fallback: GNSS plugin → remote repeater GNSS → timeserver.

use crate::event::Event;
use crate::log_buffer::LogBuffer;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash)]
#[serde(rename_all = "snake_case")]
pub enum TimeSourceKind {
    Gnss,
    RemoteGnss,
    Timeserver,
    None,
}

impl std::fmt::Display for TimeSourceKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TimeSourceKind::Gnss => write!(f, "gnss"),
            TimeSourceKind::RemoteGnss => write!(f, "remote_gnss"),
            TimeSourceKind::Timeserver => write!(f, "timeserver"),
            TimeSourceKind::None => write!(f, "none"),
        }
    }
}

/// A provider that can report whether valid time is available.
pub trait TimeSource: Send + Sync {
    fn kind(&self) -> TimeSourceKind;
    fn is_available(&self) -> bool;
    fn description(&self) -> &str;
}

/// Fallback order manager. Logs every switch.
pub struct TimeSourceManager {
    sources: Vec<Box<dyn TimeSource>>,
    active: TimeSourceKind,
    logs: Arc<LogBuffer>,
}

impl TimeSourceManager {
    pub fn new(logs: Arc<LogBuffer>) -> Self {
        Self {
            sources: Vec::new(),
            active: TimeSourceKind::None,
            logs,
        }
    }

    pub fn register(&mut self, source: Box<dyn TimeSource>) {
        self.sources.push(source);
        self.sort_by_priority();
    }

    fn sort_by_priority(&mut self) {
        self.sources.sort_by_key(|s| match s.kind() {
            TimeSourceKind::Gnss => 0,
            TimeSourceKind::RemoteGnss => 1,
            TimeSourceKind::Timeserver => 2,
            TimeSourceKind::None => 99,
        });
    }

    pub fn active(&self) -> TimeSourceKind {
        self.active
    }

    /// Re-evaluate availability and switch if needed. Returns an event on switch.
    pub fn evaluate(&mut self) -> Option<Event> {
        let next = self
            .sources
            .iter()
            .find(|s| s.is_available())
            .map(|s| s.kind())
            .unwrap_or(TimeSourceKind::None);

        if next == self.active {
            return None;
        }

        let from = self.active;
        let reason = match next {
            TimeSourceKind::None => "no time source available".to_string(),
            other => {
                let desc = self
                    .sources
                    .iter()
                    .find(|s| s.kind() == other)
                    .map(|s| s.description().to_string())
                    .unwrap_or_default();
                format!("selected {other} ({desc})")
            }
        };
        self.logs
            .info(format!("Time source switch: {from} -> {next}: {reason}"));
        self.active = next;
        Some(Event::TimeSourceSwitch {
            from,
            to: next,
            reason,
        })
    }
}

/// Simple availability toggle used by plugins and tests.
#[derive(Debug)]
pub struct ToggleTimeSource {
    kind: TimeSourceKind,
    available: std::sync::atomic::AtomicBool,
    description: String,
}

impl ToggleTimeSource {
    pub fn new(kind: TimeSourceKind, available: bool, description: impl Into<String>) -> Self {
        Self {
            kind,
            available: std::sync::atomic::AtomicBool::new(available),
            description: description.into(),
        }
    }

    pub fn set_available(&self, v: bool) {
        self.available.store(v, std::sync::atomic::Ordering::SeqCst);
    }
}

impl TimeSource for ToggleTimeSource {
    fn kind(&self) -> TimeSourceKind {
        self.kind
    }

    fn is_available(&self) -> bool {
        self.available.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn description(&self) -> &str {
        &self.description
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::InstantClock;

    #[test]
    fn fallback_order() {
        let clock = Arc::new(InstantClock);
        let logs = Arc::new(LogBuffer::new(clock));
        let mut mgr = TimeSourceManager::new(logs.clone());

        let gnss = ToggleTimeSource::new(TimeSourceKind::Gnss, false, "gpsd");
        let remote = ToggleTimeSource::new(TimeSourceKind::RemoteGnss, false, "remote");
        let ntp = ToggleTimeSource::new(TimeSourceKind::Timeserver, true, "chrony");

        // Keep pointers for toggling via shared state — re-register with Arc wrappers.
        // Use Arc by implementing TimeSource for Arc<ToggleTimeSource> pattern via Box of owned.
        // Instead, register and control through separate Arc copies.
        let gnss = Arc::new(gnss);
        let remote = Arc::new(remote);
        let ntp = Arc::new(ntp);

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

        mgr.register(Box::new(ArcSource(gnss.clone())));
        mgr.register(Box::new(ArcSource(remote.clone())));
        mgr.register(Box::new(ArcSource(ntp.clone())));

        let ev = mgr.evaluate().unwrap();
        assert_eq!(mgr.active(), TimeSourceKind::Timeserver);
        assert!(matches!(
            ev,
            Event::TimeSourceSwitch {
                to: TimeSourceKind::Timeserver,
                ..
            }
        ));

        remote.set_available(true);
        let ev = mgr.evaluate().unwrap();
        assert_eq!(mgr.active(), TimeSourceKind::RemoteGnss);
        assert!(matches!(
            ev,
            Event::TimeSourceSwitch {
                from: TimeSourceKind::Timeserver,
                to: TimeSourceKind::RemoteGnss,
                ..
            }
        ));

        gnss.set_available(true);
        let ev = mgr.evaluate().unwrap();
        assert_eq!(mgr.active(), TimeSourceKind::Gnss);
        assert!(logs.messages_containing("Time source switch").len() >= 3);
        assert!(matches!(
            ev,
            Event::TimeSourceSwitch {
                to: TimeSourceKind::Gnss,
                ..
            }
        ));
    }
}
