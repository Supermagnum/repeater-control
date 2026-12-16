//! Unix-socket client shared with the CLI protocol.

use anyhow::{Context, Result};
use repeater_core::protocol::{SocketRequest, SocketResponse};
use std::path::Path;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use uuid::Uuid;

pub struct DaemonClient {
    stream: UnixStream,
    session_id: Uuid,
}

impl DaemonClient {
    pub async fn connect(socket: &Path, callsign: &str) -> Result<Self> {
        let mut stream = UnixStream::connect(socket)
            .await
            .with_context(|| format!("connect {}", socket.display()))?;
        let session_id = login(&mut stream, callsign).await?;
        Ok(Self { stream, session_id })
    }

    pub async fn command(&mut self, line: &str) -> Result<SocketResponse> {
        roundtrip(
            &mut self.stream,
            &SocketRequest::Command {
                session_id: self.session_id,
                line: line.to_string(),
            },
        )
        .await
    }
}

async fn login(stream: &mut UnixStream, callsign: &str) -> Result<Uuid> {
    let resp = roundtrip(
        stream,
        &SocketRequest::Login {
            callsign: callsign.to_string(),
        },
    )
    .await?;
    match resp {
        SocketResponse::Ok {
            session_id: Some(id),
            ..
        } => Ok(id),
        SocketResponse::Error { message } => anyhow::bail!(message),
        other => anyhow::bail!("unexpected login response: {other:?}"),
    }
}

async fn roundtrip(stream: &mut UnixStream, req: &SocketRequest) -> Result<SocketResponse> {
    let payload = serde_json::to_string(req)? + "\n";
    stream.write_all(payload.as_bytes()).await?;
    let mut reader = BufReader::new(&mut *stream);
    let mut line = String::new();
    reader.read_line(&mut line).await?;
    Ok(serde_json::from_str(line.trim())?)
}
