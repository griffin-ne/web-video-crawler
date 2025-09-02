use thiserror::Error;

#[derive(Error, Debug)]
pub enum CrawlerError {
    #[error("HTTP request error: {0}")]
    RequestError(String),

    #[error("IO error: {0}")]
    IoError(#[from] std::io::Error),

    #[error("URL parsing error: {0}")]
    UrlParseError(#[from] url::ParseError),

    #[error("JSON serialization/deserialization error: {0}")]
    JsonError(String),

    #[error("JSON parsing error: {0}")]
    JsonParseError(#[from] serde_json::Error),

    #[error("Regex error: {0}")]
    RegexError(#[from] regex::Error),

    #[error("FFmpeg error: {0}")]
    FfmpegError(String),

    #[error("Video not found")]
    VideoNotFound,

    #[error("Video extraction failed: {0}")]
    ExtractionError(String),

    #[error("Video download failed: {0}")]
    DownloadError(String),

    #[error("Video merge failed: {0}")]
    MergeError(String),

    #[error("Anti-scraping protection detected: {0}")]
    AntiScrapingDetected(String),

    #[error("Authentication required: {0}")]
    AuthenticationRequired(String),

    #[error("Rate limited: {0}")]
    RateLimited(String),

    #[error("Proxy error: {0}")]
    ProxyError(String),

    #[error("Unsupported platform: {0}")]
    UnsupportedPlatform(String),

    #[error("Configuration error: {0}")]
    ConfigError(String),

    #[error("Unknown error: {0}")]
    Unknown(String),
}

pub type Result<T> = std::result::Result<T, CrawlerError>;