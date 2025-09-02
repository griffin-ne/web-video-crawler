pub mod error;
pub mod platform;
pub mod video;

pub use error::{CrawlerError, Result};
pub use platform::{PlatformFactory, VideoPlatform};
pub use video::{DownloadOptions, DownloadProgress, DownloadResult, DownloadStatus, PlatformType, VideoFormat, VideoInfo, VideoQuality, VideoStream};