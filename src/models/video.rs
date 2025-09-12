use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum VideoQuality {
    Best,
    UltraHD,
    FullHD,
    HD,
    SD,
    Low,
    Lowest,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum VideoFormat {
    MP4,
    FLV,
    WebM,
    AVI,
    MKV,
    TS,
    M3U8,
    DASH,
    Other(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum PlatformType {
    YouTube,
    Bilibili,
    Douyin,
    Tencent,
    IQiyi,
    Youku,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoStream {
    pub url: String,
    pub quality: VideoQuality,
    pub format: VideoFormat,
    pub is_audio_only: bool,
    pub is_video_only: bool,
    pub resolution: Option<(u32, u32)>,
    pub bitrate: Option<u32>,
    pub size: Option<u64>,
    // Additional fields needed by the code
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub codec: Option<String>,
    pub is_video: bool,
    pub is_audio: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoInfo {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub author: Option<String>,
    pub duration: Option<u64>,  // Duration in seconds
    pub thumbnail_url: Option<String>,
    pub platform: PlatformType,
    pub url: String,
    pub streams: Vec<VideoStream>,
    pub upload_date: Option<String>,
    pub view_count: Option<u64>,
    pub like_count: Option<u64>,
    pub webpage_url: String,
}

#[derive(Debug, Clone)]
pub struct DownloadOptions {
    pub output_dir: PathBuf,
    pub filename: Option<String>,
    pub quality: Option<VideoQuality>,
    pub format: Option<VideoFormat>,
    pub merge_audio_video: bool,
    pub use_proxy: bool,
    pub max_retries: u32,
    pub timeout: std::time::Duration,
    pub user_agent: Option<String>,
    pub cookies: Option<String>,
    pub headers: Option<std::collections::HashMap<String, String>>,
    // Additional fields needed by main.rs
    pub preferred_quality: VideoQuality,
    pub output_format: String,
    pub keep_separate_files: bool,
    pub max_concurrent_downloads: Option<usize>,
    pub chunk_size: Option<usize>,
    pub retry_count: Option<u32>,
    pub retry_delay: Option<std::time::Duration>,
}

impl Default for DownloadOptions {
    fn default() -> Self {
        Self {
            output_dir: std::env::current_dir().unwrap_or_else(|_| PathBuf::from("./")),
            filename: None,
            quality: Some(VideoQuality::HD),
            format: Some(VideoFormat::MP4),
            merge_audio_video: true,
            use_proxy: false,
            max_retries: 3,
            timeout: std::time::Duration::from_secs(30),
            user_agent: None,
            cookies: None,
            headers: None,
            // New fields
            preferred_quality: VideoQuality::Best,
            output_format: "mp4".to_string(),
            keep_separate_files: false,
            max_concurrent_downloads: Some(5),
            chunk_size: Some(1024 * 1024),
            retry_count: Some(3),
            retry_delay: Some(std::time::Duration::from_secs(5)),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DownloadProgress {
    pub total_size: Option<u64>,
    pub downloaded: u64,
    pub speed: f64,  // Bytes per second
    pub eta: Option<std::time::Duration>,
    pub status: DownloadStatus,
    // Additional fields needed by main.rs
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: Option<u32>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DownloadStatus {
    Initializing,
    Downloading,
    Merging,
    Completed,
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct DownloadResult {
    pub video_info: VideoInfo,
    pub output_path: PathBuf,
    pub download_time: std::time::Duration,
    pub file_size: u64,
}