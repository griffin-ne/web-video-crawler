use async_trait::async_trait;
use url::Url;

use crate::models::error::Result;
use crate::models::video::{DownloadOptions, DownloadResult, VideoInfo};

#[async_trait]
pub trait VideoPlatform: Send + Sync {
    /// Returns the name of the platform
    fn name(&self) -> &'static str;

    /// Checks if the URL is supported by this platform
    fn is_url_supported(&self, url: &str) -> bool;

    /// Extracts video information from the URL
    async fn extract_video_info(&self, url: &str) -> Result<VideoInfo>;

    /// Downloads the video
    async fn download_video(
        &self,
        video_info: &VideoInfo,
        options: &DownloadOptions,
    ) -> Result<DownloadResult>;

    /// Validates the URL format
    fn validate_url(&self, url: &str) -> Result<Url> {
        let url = Url::parse(url).map_err(|e| {
            crate::models::error::CrawlerError::UrlParseError(e)
        })?;
        
        if !self.is_url_supported(url.as_str()) {
            return Err(crate::models::error::CrawlerError::UnsupportedPlatform(
                format!("URL not supported by {}", self.name())
            ));
        }
        
        Ok(url)
    }
}

/// Factory for creating platform instances based on URL
pub struct PlatformFactory {
    platforms: Vec<Box<dyn VideoPlatform>>,
}

impl PlatformFactory {
    pub fn new() -> Self {
        Self {
            platforms: Vec::new(),
        }
    }

    pub fn register<P: VideoPlatform + 'static>(&mut self, platform: P) {
        self.platforms.push(Box::new(platform));
    }

    pub fn get_platform_for_url(&self, url: &str) -> Option<&dyn VideoPlatform> {
        self.platforms
            .iter()
            .find(|platform| platform.is_url_supported(url))
            .map(|platform| platform.as_ref())
    }
}

impl Default for PlatformFactory {
    fn default() -> Self {
        Self::new()
    }
}