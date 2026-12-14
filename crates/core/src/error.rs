use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("{0}")]
    Message(String),

    #[error("permission denied: {0}")]
    PermissionDenied(String),

    #[error("invalid module id: {0}")]
    InvalidModule(u8),

    #[error("RF power {requested} W exceeds maximum {max} W; the current PA will saturate")]
    PowerLimit { requested: f64, max: f64 },

    #[error("frequency conflict: module {other} already uses TX frequency {freq_mhz} MHz")]
    FrequencyConflict { other: u8, freq_mhz: f64 },

    #[error("invalid or missing flowgraph: {0}")]
    InvalidFlowgraph(String),

    #[error("TX is shut down on module {0}; admin must run 'module {0} reset-tx'")]
    TxShutdown(u8),

    #[error("configuration error: {0}")]
    Config(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),

    #[error("plugin error: {0}")]
    Plugin(String),
}

impl Error {
    pub fn msg(s: impl Into<String>) -> Self {
        Error::Message(s.into())
    }
}
