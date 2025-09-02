use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

use crate::models::error::{CrawlerError, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxySettings {
    pub enabled: bool,
    pub url: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub timeout_secs: u64,
}

impl Default for ProxySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            url: None,
            username: None,
            password: None,
            timeout_secs: crate::config::constants::DEFAULT_PROXY_TIMEOUT_SECS,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HttpSettings {
    pub timeout_secs: u64,
    pub max_retries: u32,
    pub retry_delay_ms: u64,
    pub user_agent: String,
    pub cookies_enabled: bool,
    pub cookies_file: Option<PathBuf>,
}

impl Default for HttpSettings {
    fn default() -> Self {
        Self {
            timeout_secs: crate::config::constants::DEFAULT_TIMEOUT_SECS,
            max_retries: crate::config::constants::DEFAULT_MAX_RETRIES,
            retry_delay_ms: crate::config::constants::DEFAULT_RETRY_DELAY_MS,
            user_agent: crate::config::constants::DEFAULT_USER_AGENT.to_string(),
            cookies_enabled: false,
            cookies_file: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadSettings {
    pub output_dir: PathBuf,
    pub chunk_size: usize,
    pub concurrent_downloads: usize,
    pub create_output_dir: bool,
    pub overwrite_existing: bool,
    pub filename_template: String,
    pub organize_by_platform: bool,
}

impl Default for DownloadSettings {
    fn default() -> Self {
        Self {
            output_dir: PathBuf::from(crate::config::constants::DEFAULT_DOWNLOAD_DIR),
            chunk_size: crate::config::constants::DEFAULT_CHUNK_SIZE,
            concurrent_downloads: crate::config::constants::DEFAULT_CONCURRENT_DOWNLOADS,
            create_output_dir: true,
            overwrite_existing: false,
            filename_template: "{title}.{ext}".to_string(),
            organize_by_platform: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FfmpegSettings {
    pub ffmpeg_path: Option<PathBuf>,
    pub ffprobe_path: Option<PathBuf>,
    pub hardware_acceleration: bool,
    pub extra_args: Vec<String>,
}

impl Default for FfmpegSettings {
    fn default() -> Self {
        Self {
            ffmpeg_path: None,
            ffprobe_path: None,
            hardware_acceleration: false,
            extra_args: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RateLimitSettings {
    pub enabled: bool,
    pub requests_per_minute: u32,
}

impl Default for RateLimitSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            requests_per_minute: crate::config::constants::DEFAULT_REQUESTS_PER_MINUTE,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub proxy: ProxySettings,
    pub http: HttpSettings,
    pub download: DownloadSettings,
    pub ffmpeg: FfmpegSettings,
    pub rate_limit: RateLimitSettings,
    pub verbose: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            proxy: ProxySettings::default(),
            http: HttpSettings::default(),
            download: DownloadSettings::default(),
            ffmpeg: FfmpegSettings::default(),
            rate_limit: RateLimitSettings::default(),
            verbose: false,
        }
    }
}

impl Settings {
    pub fn load_from_file<P: AsRef<Path>>(path: P) -> Result<Self> {
        let content = fs::read_to_string(path)
            .map_err(|e| CrawlerError::ConfigError(format!("Failed to read config file: {}", e)))?;
        
        let settings: Settings = serde_json::from_str(&content)
            .map_err(|e| CrawlerError::ConfigError(format!("Failed to parse config file: {}", e)))?;
        
        Ok(settings)
    }
    
    pub fn save_to_file<P: AsRef<Path>>(&self, path: P) -> Result<()> {
        let content = serde_json::to_string_pretty(self)
            .map_err(|e| CrawlerError::ConfigError(format!("Failed to serialize config: {}", e)))?;
        
        fs::write(path, content)
            .map_err(|e| CrawlerError::ConfigError(format!("Failed to write config file: {}", e)))?;
        
        Ok(())
    }
}