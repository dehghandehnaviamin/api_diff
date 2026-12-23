use std::path::PathBuf;
use thiserror::Error;

pub type Result<T> = std::result::Result<T, SpecquakeError>;

#[derive(Debug, Error)]
pub enum SpecquakeError {
    #[error("failed to read file '{path}': {source}")]
    IoRead {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to write file '{path}': {source}")]
    IoWrite {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to parse OpenAPI spec '{path}': {message}")]
    Parse { path: PathBuf, message: String },

    #[error("unsupported OpenAPI version '{version}' in '{path}'")]
    UnsupportedVersion { path: PathBuf, version: String },

    #[error("configuration error: {0}")]
    Config(String),

    #[error("terminal error: {0}")]
    Terminal(String),

    #[error("report generation failed: {0}")]
    Report(String),

    #[error("{0}")]
    Other(String),
}

impl SpecquakeError {
    pub fn parse(path: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self::Parse {
            path: path.into(),
            message: message.into(),
        }
    }
}
