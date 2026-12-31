use thiserror::Error;

#[derive(Debug, Error)]
pub enum CodecError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Unsupported or unrecognized media format")]
    UnsupportedFormat,

    #[error("Decode failed: {0}")]
    DecodeFailed(String),

    #[error("GPU compute error: {0}")]
    GpuError(String),

    #[error("Invalid parameters: {0}")]
    InvalidParam(String),

    #[error("Decode cancelled")]
    Cancelled,

    #[error("Unsupported operating system or architecture: {0}")]
    UnsupportedPlatform(String),
}

pub type CodecResult<T> = Result<T, CodecError>;
