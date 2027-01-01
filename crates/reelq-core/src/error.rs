use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Usage(String),
    #[error("{0}")]
    Auth(String),
    #[error("not enough LTX credits: {0} (add credits at https://console.ltx.io/)")]
    Funds(String),
    #[error("LTX API error {status} ({kind}): {message}")]
    Api {
        status: u16,
        kind: String,
        message: String,
    },
    #[error("network error: {0}")]
    Network(String),
    #[error("job failed ({kind}): {message}")]
    JobFailed { kind: String, message: String },
    #[error("{0}")]
    NeedsConfirmation(String),
    #[error("{0}")]
    Timeout(String),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// Short machine-readable name used in `--json` output.
    pub fn code(&self) -> &str {
        match self {
            Error::Io(_) => "io_error",
            Error::Usage(_) => "usage_error",
            Error::Auth(_) => "authentication_error",
            Error::Funds(_) => "insufficient_funds_error",
            Error::Api { kind, .. } | Error::JobFailed { kind, .. } => kind,
            Error::Network(_) => "network_error",
            Error::NeedsConfirmation(_) => "confirmation_required",
            Error::Timeout(_) => "wait_timeout",
            Error::Other(_) => "error",
        }
    }
}
