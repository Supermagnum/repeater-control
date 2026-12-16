//! Users, roles, and concurrent sessions.
//!
//! Configuration changes are serialized (one writer at a time).
//! Any number of users may monitor simultaneously.

use crate::error::{Error, Result};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Admin,
    User,
}

impl Role {
    pub fn can_configure(self) -> bool {
        matches!(self, Role::Admin)
    }

    pub fn can_reset_tx(self) -> bool {
        matches!(self, Role::Admin)
    }

    pub fn can_load_flowgraph(self) -> bool {
        matches!(self, Role::Admin)
    }

    pub fn can_set_power(self) -> bool {
        matches!(self, Role::Admin)
    }

    pub fn can_set_temperature(self) -> bool {
        // Simulated temperature injection is admin-only.
        matches!(self, Role::Admin)
    }

    pub fn can_monitor(self) -> bool {
        true
    }
}

impl std::fmt::Display for Role {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Role::Admin => write!(f, "admin"),
            Role::User => write!(f, "user"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct User {
    pub callsign: String,
    pub role: Role,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Session {
    pub id: Uuid,
    pub user: User,
}

/// Manages sessions and serializes configuration writes.
pub struct SessionManager {
    sessions: RwLock<HashMap<Uuid, Session>>,
    users: RwLock<HashMap<String, User>>,
    /// Held exclusively while applying configuration changes.
    config_lock: Mutex<()>,
}

impl SessionManager {
    pub fn new() -> Self {
        let mut users = HashMap::new();
        users.insert(
            "SYSOP".into(),
            User {
                callsign: "SYSOP".into(),
                role: Role::Admin,
            },
        );
        users.insert(
            "N0CALL".into(),
            User {
                callsign: "N0CALL".into(),
                role: Role::User,
            },
        );
        Self {
            sessions: RwLock::new(HashMap::new()),
            users: RwLock::new(users),
            config_lock: Mutex::new(()),
        }
    }

    pub fn add_user(&self, user: User) {
        self.users.write().insert(user.callsign.clone(), user);
    }

    /// Insert or replace users from configuration (or an admin command).
    /// Existing callsigns not listed are left unchanged.
    pub fn apply_users(&self, users: impl IntoIterator<Item = User>) {
        let mut map = self.users.write();
        for user in users {
            map.insert(user.callsign.clone(), user);
        }
    }

    pub fn get_user(&self, callsign: &str) -> Option<User> {
        self.users.read().get(callsign).cloned()
    }

    pub fn list_users(&self) -> Vec<User> {
        let mut users: Vec<_> = self.users.read().values().cloned().collect();
        users.sort_by(|a, b| a.callsign.cmp(&b.callsign));
        users
    }

    pub fn login(&self, callsign: &str) -> Result<Session> {
        let user = self
            .get_user(callsign)
            .ok_or_else(|| Error::msg(format!("unknown callsign: {callsign}")))?;
        let session = Session {
            id: Uuid::new_v4(),
            user,
        };
        self.sessions.write().insert(session.id, session.clone());
        Ok(session)
    }

    pub fn logout(&self, id: Uuid) {
        self.sessions.write().remove(&id);
    }

    pub fn get_session(&self, id: Uuid) -> Option<Session> {
        self.sessions.read().get(&id).cloned()
    }

    pub fn list_sessions(&self) -> Vec<Session> {
        self.sessions.read().values().cloned().collect()
    }

    /// Acquire exclusive configuration-write access.
    pub fn with_config_write<F, T>(&self, f: F) -> T
    where
        F: FnOnce() -> T,
    {
        let _guard = self.config_lock.lock();
        f()
    }

    pub fn require_role(
        session: &Session,
        check: impl Fn(Role) -> bool,
        action: &str,
    ) -> Result<()> {
        if check(session.user.role) {
            Ok(())
        } else {
            Err(Error::PermissionDenied(format!(
                "{} requires elevated role; {} is {}",
                action, session.user.callsign, session.user.role
            )))
        }
    }
}

impl Default for SessionManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Shared session manager.
pub type SharedSessions = Arc<SessionManager>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_can_configure_user_cannot() {
        assert!(Role::Admin.can_configure());
        assert!(!Role::User.can_configure());
        assert!(Role::Admin.can_reset_tx());
        assert!(!Role::User.can_reset_tx());
        assert!(Role::User.can_monitor());
    }

    #[test]
    fn multiple_sessions() {
        let mgr = SessionManager::new();
        let a = mgr.login("SYSOP").unwrap();
        let b = mgr.login("N0CALL").unwrap();
        assert_ne!(a.id, b.id);
        assert_eq!(mgr.list_sessions().len(), 2);
    }

    #[test]
    fn config_write_serialized() {
        let mgr = SessionManager::new();
        let mut counter = 0;
        mgr.with_config_write(|| {
            counter += 1;
        });
        mgr.with_config_write(|| {
            counter += 1;
        });
        assert_eq!(counter, 2);
    }

    #[test]
    fn apply_users_adds_and_overrides() {
        let mgr = SessionManager::new();
        mgr.apply_users([
            User {
                callsign: "LA1XYZ".into(),
                role: Role::Admin,
            },
            User {
                callsign: "N0CALL".into(),
                role: Role::Admin,
            },
        ]);
        assert_eq!(mgr.get_user("LA1XYZ").unwrap().role, Role::Admin);
        assert_eq!(mgr.get_user("N0CALL").unwrap().role, Role::Admin);
        assert!(mgr.get_user("SYSOP").is_some());
    }
}
