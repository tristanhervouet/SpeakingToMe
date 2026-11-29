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
}

pub type Result<T> = std::result::Result<T, Error>;
