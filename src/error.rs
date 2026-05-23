use thiserror::Error;

#[derive(Debug, Error)]
pub enum SpottyError {
    #[error("{0}")]
    Generic(String),

    #[error("{0}")]
    Usage(String),

    #[error("{0}")]
    ConfigMissing(String),

    #[error("{0}")]
    ConfigInvalid(String),

    #[error("{0}")]
    AuthFailed(String),

    #[error("{0}")]
    Network(String),

    #[error("{0}")]
    ApiError(String),

    #[error("{0}")]
    FileNotFound(String),

    #[error("{0}")]
    FrontMatter(String),

    /// Post was created on Blogger but the front matter write-back failed.
    /// Carries the IDs so the user can patch the file by hand.
    #[error("post created remotely but local write-back failed: id={blogger_id} url={blogger_url}: {message}")]
    WritebackFailed {
        blogger_id: String,
        blogger_url: String,
        message: String,
    },
}

impl SpottyError {
    pub fn exit_code(&self) -> u8 {
        match self {
            SpottyError::Generic(_) => 1,
            SpottyError::Usage(_) => 2,
            SpottyError::ConfigMissing(_) => 10,
            SpottyError::ConfigInvalid(_) => 11,
            SpottyError::AuthFailed(_) => 20,
            SpottyError::Network(_) => 30,
            SpottyError::ApiError(_) => 31,
            SpottyError::FileNotFound(_) => 40,
            SpottyError::FrontMatter(_) => 41,
            SpottyError::WritebackFailed { .. } => 50,
        }
    }

    pub fn code_name(&self) -> &'static str {
        match self {
            SpottyError::Generic(_) => "GENERIC",
            SpottyError::Usage(_) => "USAGE",
            SpottyError::ConfigMissing(_) => "CONFIG_MISSING",
            SpottyError::ConfigInvalid(_) => "CONFIG_INVALID",
            SpottyError::AuthFailed(_) => "AUTH_FAILED",
            SpottyError::Network(_) => "NETWORK",
            SpottyError::ApiError(_) => "API_ERROR",
            SpottyError::FileNotFound(_) => "FILE_NOT_FOUND",
            SpottyError::FrontMatter(_) => "FRONTMATTER",
            SpottyError::WritebackFailed { .. } => "WRITEBACK_FAILED",
        }
    }
}

pub type SpottyResult<T> = Result<T, SpottyError>;

/// Classify a reqwest error as either a network failure or an API failure.
/// Transport-level problems (DNS, connect, timeout) -> Network.
/// HTTP-level error responses are turned into ApiError at the call site.
pub fn classify_reqwest(err: reqwest::Error) -> SpottyError {
    if err.is_timeout() || err.is_connect() || err.is_request() {
        SpottyError::Network(format!("network error: {err}"))
    } else {
        SpottyError::Network(format!("transport error: {err}"))
    }
}
