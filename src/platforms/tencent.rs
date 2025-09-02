use log::{debug, error, info, warn};
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use url::Url;
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, ACCEPT_LANGUAGE, ACCEPT_ENCODING, USER_AGENT, REFERER};

use crate::config::constants::TENCENT_URL_PATTERNS;
use crate::downloader::http_downloader::HttpDownloader;
use crate::downloader::m3u8_downloader::M3u8Downloader;
use crate::models::error::{CrawlerError, Result};
use crate::models::platform::VideoPlatform;
use crate::models::video::{DownloadOptions, DownloadProgress, VideoFormat, VideoInfo, VideoQuality, VideoStream};
use crate::utils::http_utils::HttpClient;

pub struct Tencent {
    http_client: HttpClient,
}

impl Tencent {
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
        
        headers
    }

    /// Extract video ID from Tencent Video URL
    pub fn extract_video_id(&self, url: &str) -> Result<String> {
        // Extract video ID from URL
        let video_regex = Regex::new(r"v\.qq\.com/x/cover/\w+/(\w+)\.html").unwrap();
        if let Some(captures) = video_regex.captures(url) {
            if let Some(id_match) = captures.get(1) {
                return Ok(id_match.as_str().to_string());
            }
        }

        // Try another pattern
        let video_regex2 = Regex::new(r"v\.qq\.com/x/page/(\w+)\.html").unwrap();
        if let Some(captures) = video_regex2.captures(url) {
            if let Some(id_match) = captures.get(1) {
                return Ok(id_match.as_str().to_string());
            }
        }

        // Try mobile pattern
        let mobile_regex = Regex::new(r"m\.v\.qq\.com/\w+/\w+/\w+/(\w+)\.html").unwrap();
        if let Some(captures) = mobile_regex.captures(url) {
            if let Some(id_match) = captures.get(1) {
                return Ok(id_match.as_str().to_string());
            }
        }

        // Extract from URL parameters
        if let Ok(parsed_url) = Url::parse(url) {
            if let Some(vid) = parsed_url.query_pairs().find_map(|(key, value)| {
                if key == "vid" {
                    Some(value.to_string())
                } else {
                    None
                }
            }) {
                return Ok(vid);
            }
        }

        Err(CrawlerError::ExtractionError(
            format!("Could not extract Tencent video ID from URL: {}", url)
        ))
    }

    /// Fetch video information from Tencent Video
    async fn fetch_video_info(&self, video_id: &str) -> Result<VideoInfo> {
        // Construct API URL
        let api_url = format!("https://vv.video.qq.com/getinfo?otype=json&appver=3.4.40&platform=11&vid={}", video_id);
        
        // Fetch video info from API
        let response = self.http_client.get(&api_url).await?;
        let text = response.text().await.map_err(|e| {
            CrawlerError::DownloadError(format!("Failed to get Tencent API response: {}", e))
        })?;
        
        // The API returns JSON wrapped in a function call, we need to extract the JSON part
        let json_text = text.trim_start_matches("QZOutputJson=").trim_end_matches(";");
        let json: Value = serde_json::from_str(json_text).map_err(|e| {
            CrawlerError::JsonError(format!("Failed to parse Tencent API response: {}", e))
        })?;
        
        // Check if the API returned an error
        if json["exem"].as_str().unwrap_or("") != "" {
            let message = json["exem"].as_str().unwrap_or("Unknown error");
            return Err(CrawlerError::ExtractionError(
                format!("Tencent API error: {}", message)
            ));
        }
        
        // Extract basic video information
        let title = json["vl"]["vi"][0]["ti"].as_str().unwrap_or("Unknown Title").to_string();
        let duration = json["vl"]["vi"][0]["td"].as_str().unwrap_or("0")
            .parse::<f64>().unwrap_or(0.0);
        
        // Extract video streams
        let mut streams = Vec::new();
        
        // Extract formats
        if let Some(formats) = json["fl"]["fi"].as_array() {
            for format in formats {
                let format_id = format["id"].as_i64().unwrap_or(0);
                let format_name = format["name"].as_str().unwrap_or("");
                let format_desc = format["cname"].as_str().unwrap_or("");
                
                // Get video URL for this format
                let url = self.get_video_url(video_id, format_id as u32).await?;
                
                // Determine quality based on format ID
                let (quality, width, height) = match format_id {
                    10 => (VideoQuality::Lowest, 320, 180),   // FLU
                    20 => (VideoQuality::Low, 640, 360),      // SD
                    30 => (VideoQuality::SD, 852, 480),       // HD
                    40 => (VideoQuality::HD, 1280, 720),      // SHD
                    50 => (VideoQuality::FullHD, 1920, 1080), // FHD
                    60 => (VideoQuality::UltraHD, 3840, 2160), // 4K
                    _ => (VideoQuality::SD, 852, 480),        // Default to SD
                };
                
                streams.push(VideoStream {
                    id: format_id.to_string(),
                    url,
                    quality,
                    format: VideoFormat::MP4,
                    width: Some(width),
                    height: Some(height),
                    bitrate: None,
                    codec: Some(format_name.to_string()),
                    is_video: true,
                    is_audio: true,
                    size: None,
                });
            }
        }
        
        if streams.is_empty() {
            return Err(CrawlerError::ExtractionError(
                format!("No streams found for Tencent video: {}", video_id)
            ));
        }
        
        Ok(VideoInfo {
            id: video_id.to_string(),
            title,
            author: json["vl"]["vi"][0]["uploader"].as_str().unwrap_or("Unknown").to_string(),
            duration,
            streams,
            thumbnail_url: json["vl"]["vi"][0]["pic"].as_str().map(|s| s.to_string()),
            webpage_url: format!("https://v.qq.com/x/page/{}.html", video_id),
        })
    }

    /// Get video URL for a specific format
    async fn get_video_url(&self, video_id: &str, format_id: u32) -> Result<String> {
        // Construct API URL
        let api_url = format!(
            "https://vv.video.qq.com/getkey?otype=json&appver=3.4.40&platform=11&vid={}&format={}",
            video_id, format_id
        );
        
        // Fetch video key from API
        let response = self.http_client.get(&api_url).await?;
        let text = response.text().await.map_err(|e| {
            CrawlerError::DownloadError(format!("Failed to get Tencent key API response: {}", e))
        })?;
        
        // The API returns JSON wrapped in a function call, we need to extract the JSON part
        let json_text = text.trim_start_matches("QZOutputJson=").trim_end_matches(";");
        let json: Value = serde_json::from_str(json_text).map_err(|e| {
            CrawlerError::JsonError(format!("Failed to parse Tencent key API response: {}", e))
        })?;
        
        // Check if the API returned an error
        if json["exem"].as_str().unwrap_or("") != "" {
            let message = json["exem"].as_str().unwrap_or("Unknown error");
            return Err(CrawlerError::ExtractionError(
                format!("Tencent key API error: {}", message)
            ));
        }
        
        // Construct video URL
        let filename = json["filename"].as_str().unwrap_or("");
        let key = json["key"].as_str().unwrap_or("");
        
        if filename.is_empty() || key.is_empty() {
            return Err(CrawlerError::ExtractionError(
                format!("Failed to get filename or key for Tencent video: {}", video_id)
            ));
        }
        
        // For simplicity, we'll return a placeholder URL
        // In a real implementation, you would construct the actual URL using the filename and key
        Ok(format!("https://vv.video.qq.com/getm3u8?vid={}&format={}&filename={}&key={}", 
                  video_id, format_id, filename, key))
    }
}

impl VideoPlatform for Tencent {
    fn name(&self) -> String {
        "Tencent Video".to_string()
    }

    fn is_url_supported(&self, url: &str) -> bool {
        TENCENT_URL_PATTERNS.iter().any(|pattern| url.contains(pattern))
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
            VideoQuality::UltraHD => streams
                .iter()
                .filter(|s| s.quality == VideoQuality::UltraHD)
                .max_by_key(|s| s.bitrate.unwrap_or(0)),
            VideoQuality::FullHD => streams
                .iter()
                .filter(|s| s.quality <= VideoQuality::FullHD)
                .max_by_key(|s| {
                    if s.quality == VideoQuality::FullHD {
                        s.bitrate.unwrap_or(0) + 1000000 // Prioritize FullHD
                    } else {
                        s.bitrate.unwrap_or(0)
                    }
                }),
            VideoQuality::HD => streams
                .iter()
                .filter(|s| s.quality <= VideoQuality::HD)
                .max_by_key(|s| {
                    if s.quality == VideoQuality::HD {
                        s.bitrate.unwrap_or(0) + 1000000 // Prioritize HD
                    } else {
                        s.bitrate.unwrap_or(0)
                    }
                }),
            VideoQuality::SD => streams
                .iter()
                .filter(|s| s.quality <= VideoQuality::SD)
                .max_by_key(|s| {
                    if s.quality == VideoQuality::SD {
                        s.bitrate.unwrap_or(0) + 1000000 // Prioritize SD
                    } else {
                        s.bitrate.unwrap_or(0)
                    }
                }),
            VideoQuality::Low => streams
                .iter()
                .filter(|s| s.quality <= VideoQuality::Low)
                .max_by_key(|s| {
                    if s.quality == VideoQuality::Low {
                        s.bitrate.unwrap_or(0) + 1000000 // Prioritize Low
                    } else {
                        s.bitrate.unwrap_or(0)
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
        
        // Check if the URL is an M3U8 playlist
        if stream.url.contains(".m3u8") {
            // Use M3U8 downloader
            let mut m3u8_downloader = M3u8Downloader::new(self.http_client.clone(), options.max_concurrent_downloads.unwrap_or(5));
            
            // Set progress callback
            if let Some(callback) = progress_callback {
                m3u8_downloader.set_progress_callback(move |progress| {
                    callback(progress);
                });
            }
            
            // Download the M3U8 stream
            let output_file = m3u8_downloader.download(&stream.url, output_path, options).await?;
            
            Ok(output_file)
        } else {
            // Use HTTP downloader for direct download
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
}