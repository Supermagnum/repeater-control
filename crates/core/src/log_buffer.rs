//! In-memory log buffer used by tests and the CLI `logs` command.

use crate::clock::Clock;
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::sync::Arc;

const DEFAULT_CAPACITY: usize = 10_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    pub unix_secs: u64,
    pub level: String,
    pub message: String,
}

pub struct LogBuffer {
    entries: Mutex<VecDeque<LogEntry>>,
    capacity: usize,
    clock: Arc<dyn Clock>,
}

impl LogBuffer {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            entries: Mutex::new(VecDeque::new()),
            capacity: DEFAULT_CAPACITY,
            clock,
        }
    }

    pub fn info(&self, message: impl Into<String>) {
        self.push("INFO", message.into());
    }

    pub fn warn(&self, message: impl Into<String>) {
        self.push("WARN", message.into());
    }

    pub fn error(&self, message: impl Into<String>) {
        self.push("ERROR", message.into());
    }

    pub fn alarm(&self, message: impl Into<String>) {
        self.push("ALARM", message.into());
    }

    fn push(&self, level: &str, message: String) {
        tracing::info!(%level, %message);
        let entry = LogEntry {
            unix_secs: self.clock.unix_secs(),
            level: level.to_string(),
            message,
        };
        let mut guard = self.entries.lock();
        if guard.len() >= self.capacity {
            guard.pop_front();
        }
        guard.push_back(entry);
    }

    pub fn entries(&self) -> Vec<LogEntry> {
        self.entries.lock().iter().cloned().collect()
    }

    pub fn messages_containing(&self, needle: &str) -> Vec<String> {
        self.entries()
            .into_iter()
            .filter(|e| e.message.contains(needle))
            .map(|e| e.message)
            .collect()
    }

    pub fn clear(&self) {
        self.entries.lock().clear();
    }
}
