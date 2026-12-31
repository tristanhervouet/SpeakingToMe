#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("missing API key: {0}")]
    MissingKey(&'static str),
    #[error("network error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("{provider} returned HTTP {status}: {body}")]
    Api {
        provider: &'static str,
        status: u16,
        body: String,
    },
    #[error("unexpected response from {0}: {1}")]
    BadResponse(&'static str, String),
    #[error("audio: {0}")]
    Audio(String),
    #[error("offline recognition: {0}")]
    Local(String),
}

impl Error {
    /// Short code the interface turns into a sentence: E:network, E:quota...
    pub fn code(&self) -> &'static str {
        match self {
            Self::MissingKey(_) => "E:no_key",
            Self::Http(e) if e.is_timeout() => "E:timeout",
            Self::Http(_) => "E:network",
            Self::Api { status: 401 | 403, .. } => "E:bad_key",
            Self::Api { status: 402 | 429, .. } => "E:quota",
            Self::Api { status: 500.., .. } => "E:service",
            Self::Api { .. } | Self::BadResponse(..) => "E:provider",
            Self::Audio(_) => "E:audio",
            Self::Local(_) => "E:local",
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
