//! Application state, menus, and confirm dialogs.

use crate::model::StatusSnapshot;
use ratatui::widgets::ListState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuItem {
    Modules,
    Frequencies,
    Users,
    Logs,
    TimeGnss,
    System,
}

impl MenuItem {
    pub const ALL: [MenuItem; 6] = [
        MenuItem::Modules,
        MenuItem::Frequencies,
        MenuItem::Users,
        MenuItem::Logs,
        MenuItem::TimeGnss,
        MenuItem::System,
    ];

    pub fn label(self) -> &'static str {
        match self {
            MenuItem::Modules => "Modules",
            MenuItem::Frequencies => "Frequencies",
            MenuItem::Users => "Users",
            MenuItem::Logs => "Logs",
            MenuItem::TimeGnss => "Time/GNSS",
            MenuItem::System => "System",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PendingAction {
    pub label: String,
    pub command: String,
}

#[derive(Debug)]
pub struct App {
    pub menu: ListState,
    pub snapshot: StatusSnapshot,
    pub ascii: bool,
    pub demo: bool,
    pub quit: bool,
    pub confirm: Option<PendingAction>,
    pub status_line: String,
    /// Actions available for the current menu (navigable with Tab / Enter).
    pub action_idx: usize,
}

impl App {
    pub fn new(demo: bool, ascii: bool) -> Self {
        let mut menu = ListState::default();
        menu.select(Some(0));
        Self {
            menu,
            snapshot: if demo {
                StatusSnapshot::demo()
            } else {
                StatusSnapshot::default()
            },
            ascii,
            demo,
            quit: false,
            confirm: None,
            status_line: if demo {
                "demo mode (mock status)".into()
            } else {
                "connecting...".into()
            },
            action_idx: 0,
        }
    }

    pub fn selected_menu(&self) -> MenuItem {
        MenuItem::ALL[self.menu.selected().unwrap_or(0)]
    }

    pub fn next_menu(&mut self) {
        let i = self.menu.selected().unwrap_or(0);
        let next = (i + 1) % MenuItem::ALL.len();
        self.menu.select(Some(next));
        self.action_idx = 0;
    }

    pub fn prev_menu(&mut self) {
        let i = self.menu.selected().unwrap_or(0);
        let prev = if i == 0 {
            MenuItem::ALL.len() - 1
        } else {
            i - 1
        };
        self.menu.select(Some(prev));
        self.action_idx = 0;
    }

    pub fn apply_snapshot(&mut self, mut snap: StatusSnapshot) {
        // Preserve / extend SWR sparkline across polls (poller snapshots are fresh).
        let mut history = std::mem::take(&mut self.snapshot.swr_history);
        if let Some(m) = snap.modules.first() {
            history.push(m.swr);
            if history.len() > 40 {
                let drain = history.len() - 40;
                history.drain(0..drain);
            }
        }
        if history.is_empty() && !snap.swr_history.is_empty() {
            history = snap.swr_history.clone();
        }
        snap.swr_history = history;
        self.snapshot = snap;
        if let Some(err) = &self.snapshot.last_error {
            self.status_line = format!("error: {err}");
        } else if self.snapshot.connected {
            self.status_line = "connected".into();
        }
    }

    /// RF-changing actions for the current view (need confirmation).
    pub fn actions_for_menu(&self) -> Vec<PendingAction> {
        match self.selected_menu() {
            MenuItem::Modules => {
                let mut out = Vec::new();
                for m in &self.snapshot.modules {
                    if m.tx_shutdown {
                        out.push(PendingAction {
                            label: format!("Reset TX on module {}", m.id),
                            command: format!("module {} reset-tx", m.id),
                        });
                    }
                    out.push(PendingAction {
                        label: format!("Set module {} power to 1.0 W", m.id),
                        command: format!("module {} power 1.0", m.id),
                    });
                }
                out
            }
            MenuItem::System => vec![PendingAction {
                label: "Reload configuration".into(),
                command: "reload".into(),
            }],
            MenuItem::TimeGnss => {
                let mut out = Vec::new();
                if self.demo || self.snapshot.gnss_available.is_some() {
                    out.push(PendingAction {
                        label: "Toggle GNSS available (sim)".into(),
                        command: if self.snapshot.gnss_available.unwrap_or(true) {
                            "gnss set available false".into()
                        } else {
                            "gnss set available true".into()
                        },
                    });
                }
                out
            }
            _ => Vec::new(),
        }
    }

    pub fn request_confirm_selected_action(&mut self) {
        let actions = self.actions_for_menu();
        if actions.is_empty() {
            self.status_line = "no RF actions on this page".into();
            return;
        }
        let idx = self.action_idx.min(actions.len() - 1);
        self.confirm = Some(actions[idx].clone());
    }

    pub fn next_action(&mut self) {
        let n = self.actions_for_menu().len();
        if n == 0 {
            return;
        }
        self.action_idx = (self.action_idx + 1) % n;
    }
}
