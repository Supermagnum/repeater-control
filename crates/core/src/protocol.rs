//! Unix-socket JSON protocol for external (out-of-process) plugins/bridges.
//!
//! Each message is a single JSON object terminated by a newline (`\n`).
//! External processes may be written in any language and cannot crash core.

use crate::plugin::{PluginResponse, UserInfo};
use crate::session::Role;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum SocketRequest {
    /// Authenticate / open a session for a callsign (must already exist).
    Login { callsign: String },
    /// End a session.
    Logout { session_id: Uuid },
    /// Map an external identity to a callsign/role (admin only; for bridges).
    MapIdentity {
        session_id: Uuid,
        external_id: String,
        callsign: String,
        role: Role,
    },
    /// Execute a control command line as the given session.
    Command { session_id: Uuid, line: String },
    /// Subscribe-style ping / health.
    Ping,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SocketResponse {
    Ok {
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session_id: Option<Uuid>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        user: Option<UserInfo>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data: Option<serde_json::Value>,
    },
    Error {
        message: String,
    },
    Pong,
}

impl SocketResponse {
    pub fn from_plugin(resp: PluginResponse) -> Self {
        if resp.ok {
            Self::Ok {
                message: resp.message,
                session_id: None,
                user: None,
                data: resp.data,
            }
        } else {
            Self::Error {
                message: resp.message,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_command() {
        let req = SocketRequest::Command {
            session_id: Uuid::nil(),
            line: "status".into(),
        };
        let json = serde_json::to_string(&req).unwrap();
        let back: SocketRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(req, back);
    }
}
