use log::{debug, error, info, warn};
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use url::Url;
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, ACCEPT_LANGUAGE, ACCEPT_ENCODING, USER_AGENT, REFERER};

use crate::config::constants::DOUYIN_URL_PATTERNS;
use crate::downloader::http_downloader::HttpDownloader;
use crate::models::error::{CrawlerError, Result};
use crate::models::platform::VideoPlatform;
use crate::models::video::{DownloadOptions, DownloadProgress, VideoFormat, VideoInfo, VideoQuality, VideoStream};
use crate::utils::http_utils::HttpClient;

pub struct Douyin {
    http_client: HttpClient,
}

impl Douyin {
    pub fn new(http_client: HttpClient) -> Self {
        Self { http_client }
    }

    /// Create headers to simulate a real browser request
    fn create_browser_headers(&self) -> HeaderMap {
        let mut headers = HeaderMap::new();
        
        // 添加常见的浏览器请求头
        headers.insert(ACCEPT, HeaderValue::from_static("text/html,application/xhtml+xml,application/xml;q=0.9,image/webp,*/*;q=0.8"));
        headers.insert(ACCEPT_LANGUAGE, HeaderValue::from_static("en-US,en;q=0.5"));
        headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("gzip, deflate, br"));
        headers.insert(USER_AGENT, HeaderValue::from_static("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/91.0.4472.124 Safari/537.36"));
        headers.insert("Accept-Encoding", HeaderValue::from_static("gzip, deflate, br"));
        
        headers
    }

    /// Extract video ID from Douyin URL
    pub fn extract_video_id(&self, url: &str) -> Result<String> {
        // Handle short URLs
        if url.contains("v.douyin.com") {
            // Resolve the short URL first
            let resolved_url = self.resolve_short_url(url)?;
            return self.extract_video_id(&resolved_url);
        }

        // Extract video ID from URL
        let video_regex = Regex::new(r"douyin\.com/video/(\d+)").unwrap();
        if let Some(captures) = video_regex.captures(url) {
            if let Some(id_match) = captures.get(1) {
                return Ok(id_match.as_str().to_string());
            }
        }

        // Extract from URL parameters
        if let Ok(parsed_url) = Url::parse(url) {
            if let Some(video_id) = parsed_url.query_pairs().find_map(|(key, value)| {
                if key == "video_id" || key == "item_id" {
                    Some(value.to_string())
                } else {
                    None
                }
            }) {
                return Ok(video_id);
            }
        }

        Err(CrawlerError::ExtractionError(
            format!("Could not extract Douyin video ID from URL: {}", url)
        ))
    }

    /// Resolve short URL to actual video URL
    fn resolve_short_url(&self, url: &str) -> Result<String> {
        let headers = self.create_browser_headers();
        let response = self.http_client.get_with_headers(url, Some(headers)).await?;
        let final_url = response.url().to_string();
        Ok(final_url)
    }

    /// Fetch video information from Douyin
    async fn fetch_video_info(&self, video_id: &str) -> Result<VideoInfo> {
        // Construct API URL
        let api_url = format!("https://www.iesdouyin.com/web/api/v2/aweme/iteminfo/?item_ids={}", video_id);
        
        // Fetch video info from API
        let response = self.http_client.get(&api_url).await?;
        let json: Value = response.json().await.map_err(|e| {
            CrawlerError::JsonError(format!("Failed to parse Douyin API response: {}", e))
        })?;
        
        // Check if the API returned an error
        if json["status_code"].as_i64() != Some(0) {
            let message = json["status_msg"].as_str().unwrap_or("Unknown error");
            return Err(CrawlerError::ExtractionError(
                format!("Douyin API error: {}", message)
            ));
        }
        
        // Extract basic video information
        let item = &json["item_list"][0];
        let title = item["desc"].as_str().unwrap_or("Unknown Title").to_string();
        let author = item["author"]["nickname"].as_str().unwrap_or("Unknown Author").to_string();
        let duration = item["video"]["duration"].as_i64().unwrap_or(0) as f64 / 1000.0; // Convert ms to seconds
        
        // Extract video streams
        let mut streams = Vec::new();
        
        // Extract play address (normal quality)
        if let Some(play_addr) = item["video"]["play_addr"]["url_list"].as_array() {
            if let Some(url) = play_addr.get(0).and_then(|u| u.as_str()) {
                let width = item["video"]["width"].as_u64().unwrap_or(0) as u32;
                let height = item["video"]["height"].as_u64().unwrap_or(0) as u32;
                
                // Determine quality based on height
                let quality = match height {
                    h if h >= 1080 => VideoQuality::FullHD,
                    h if h >= 720 => VideoQuality::HD,
                    h if h >= 480 => VideoQuality::SD,
                    h if h >= 360 => VideoQuality::Low,
                    _ => VideoQuality::Lowest,
                };
                
                streams.push(VideoStream {
                    id: "normal".to_string(),
                    url: url.to_string(),
                    quality,
                    format: VideoFormat::MP4,
                    width: Some(width),
                    height: Some(height),
                    bitrate: None,
                    codec: None,
                    is_video: true,
                    is_audio: true,
                    size: None,
                });
            }
        }
        
        // Extract high quality version if available
        if let Some(hd_play_addr) = item["video"]["download_addr"]["url_list"].as_array() {
            if let Some(url) = hd_play_addr.get(0).and_then(|u| u.as_str()) {
                let width = item["video"]["width"].as_u64().unwrap_or(0) as u32;
                let height = item["video"]["height"].as_u64().unwrap_or(0) as u32;
                
                streams.push(VideoStream {
                    id: "high".to_string(),
                    url: url.to_string(),
                    quality: VideoQuality::FullHD, // Assuming download address is high quality
                    format: VideoFormat::MP4,
                    width: Some(width),
                    height: Some(height),
                    bitrate: None,
                    codec: None,
                    is_video: true,
                    is_audio: true,
                    size: None,
                });
            }
        }
        
        if streams.is_empty() {
            return Err(CrawlerError::ExtractionError(
                format!("No streams found for Douyin video: {}", video_id)
            ));
        }
        
        Ok(VideoInfo {
            id: video_id.to_string(),
            title,
            author,
            duration,
            streams,
            thumbnail_url: item["video"]["cover"]["url_list"][0].as_str().map(|s| s.to_string()),
            webpage_url: format!("https://www.douyin.com/video/{}", video_id),
        })
    }
}

impl VideoPlatform for Douyin {
    fn name(&self) -> String {
        "Douyin".to_string()
    }

    fn is_url_supported(&self, url: &str) -> bool {
        DOUYIN_URL_PATTERNS.iter().any(|pattern| url.contains(pattern))
    }

    async fn extract_video_info(&self, url: &str) -> Result<VideoInfo> {
        let video_id = self.extract_video_id(url)?;
        self.fetch_video_info(&video_id).await
    }

    async fn download_video(
        &self,
        video_info: &VideoInfo,
        options: &DownloadOptions,
        output_path: &Path,
        progress_callback: Option<Box<dyn Fn(DownloadProgress) + Send + Sync>>,
    ) -> Result<PathBuf> {
        // Select stream based on quality preference
        let streams = &video_info.streams;
        if streams.is_empty() {
            return Err(CrawlerError::DownloadError(
                "No streams available for download".to_string(),
            ));
        }
        
        // Select best stream based on quality preference
        let stream = match options.preferred_quality {
            VideoQuality::Best => streams.iter().max_by_key(|s| {
                if let (Some(width), Some(height)) = (s.width, s.height) {
                    width * height
                } else {
                    0
                }
            }),
            VideoQuality::UltraHD | VideoQuality::FullHD => streams
                .iter()
                .filter(|s| s.quality >= VideoQuality::FullHD)
                .max_by_key(|s| {
                    if let (Some(width), Some(height)) = (s.width, s.height) {
                        width * height
                    } else {
                        0
                    }
                }),
            VideoQuality::HD => streams
                .iter()
                .filter(|s| s.quality >= VideoQuality::HD)
                .max_by_key(|s| {
                    if let (Some(width), Some(height)) = (s.width, s.height) {
                        width * height
                    } else {
                        0
                    }
                }),
            VideoQuality::SD => streams
                .iter()
                .filter(|s| s.quality >= VideoQuality::SD)
                .max_by_key(|s| {
                    if let (Some(width), Some(height)) = (s.width, s.height) {
                        width * height
                    } else {
                        0
                    }
                }),
            VideoQuality::Low => streams
                .iter()
                .filter(|s| s.quality >= VideoQuality::Low)
                .max_by_key(|s| {
                    if let (Some(width), Some(height)) = (s.width, s.height) {
                        width * height
                    } else {
                        0
                    }
                }),
            VideoQuality::Lowest => streams
                .iter()
                .min_by_key(|s| {
                    if let (Some(width), Some(height)) = (s.width, s.height) {
                        width * height
                    } else {
                        u32::MAX
                    }
                }),
        }.unwrap_or_else(|| streams.first().unwrap());
        
        info!(
            "Selected stream: {}x{}",
            stream.width.unwrap_or(0),
            stream.height.unwrap_or(0)
        );
        
        // Create HTTP downloader
        let mut http_downloader = HttpDownloader::new(self.http_client.clone(), options.chunk_size.unwrap_or(1024 * 1024));
        
        // Set progress callback
        if let Some(callback) = progress_callback {
            http_downloader.set_progress_callback(move |progress| {
                callback(progress);
            });
        }
        
        // Download the stream
        let output_file = http_downloader.download(&stream.url, output_path, options).await?;
        
        Ok(output_file)
    }
}