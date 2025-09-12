use log::{debug, error, info, warn};
use regex::Regex;
use serde_json::Value;
use std::path::{Path, PathBuf};
use url::Url;
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, ACCEPT_LANGUAGE, ACCEPT_ENCODING, USER_AGENT, REFERER};

use crate::config::constants::IQIYI_URL_PATTERNS;
use crate::downloader::http_downloader::HttpDownloader;
use crate::downloader::m3u8_downloader::M3u8Downloader;
use crate::models::error::{CrawlerError, Result};
use crate::models::platform::VideoPlatform;
use crate::models::video::{DownloadOptions, DownloadProgress, VideoFormat, VideoInfo, VideoQuality, VideoStream};
use crate::utils::http_utils::HttpClient;

pub struct IQiyi {
    http_client: HttpClient,
}

impl IQiyi {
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

    /// Extract video ID from iQiyi URL
    pub fn extract_video_id(&self, url: &str) -> Result<String> {
        // Extract video ID from URL
        let video_regex = Regex::new(r"iqiyi\.com/v_(\w+)\.html").unwrap();
        if let Some(captures) = video_regex.captures(url) {
            if let Some(id_match) = captures.get(1) {
                return Ok(id_match.as_str().to_string());
            }
        }

        // Try another pattern
        let video_regex2 = Regex::new(r"iqiyi\.com/\w/\w+/(\w+)\.html").unwrap();
        if let Some(captures) = video_regex2.captures(url) {
            if let Some(id_match) = captures.get(1) {
                return Ok(id_match.as_str().to_string());
            }
        }

        // Extract from URL parameters
        if let Ok(parsed_url) = Url::parse(url) {
            if let Some(tvid) = parsed_url.query_pairs().find_map(|(key, value)| {
                if key == "tvid" {
                    Some(value.to_string())
                } else {
                    None
                }
            }) {
                return Ok(tvid);
            }
        }

        Err(CrawlerError::ExtractionError(
            format!("Could not extract iQiyi video ID from URL: {}", url)
        ))
    }

    /// Fetch video information from iQiyi
    async fn fetch_video_info(&self, video_id: &str) -> Result<VideoInfo> {
        // Construct API URL
        let api_url = format!("https://pcw-api.iqiyi.com/video/video/baseinfo/{}", video_id);
        
        // Fetch video info from API
        let response = self.http_client.get(&api_url).await?;
        let json: Value = response.json().await.map_err(|e| {
            CrawlerError::JsonError(format!("Failed to parse iQiyi API response: {}", e))
        })?;
        
        // Check if the API returned an error
        if json["code"].as_str().unwrap_or("") != "A00000" {
            let message = json["msg"].as_str().unwrap_or("Unknown error");
            return Err(CrawlerError::ExtractionError(
                format!("iQiyi API error: {}", message)
            ));
        }
        
        // Extract basic video information
        let data = &json["data"];
        let title = data["name"].as_str().unwrap_or("Unknown Title").to_string();
        let duration = data["duration"].as_f64().unwrap_or(0.0);
        
        // For iQiyi, we need to fetch the playURL to get stream information
        let streams = self.fetch_video_streams(video_id).await?;
        
        if streams.is_empty() {
            return Err(CrawlerError::ExtractionError(
                format!("No streams found for iQiyi video: {}", video_id)
            ));
        }
        
        Ok(VideoInfo {
            id: video_id.to_string(),
            title,
            author: data["user"]["name"].as_str().unwrap_or("Unknown").to_string(),
            duration,
            streams,
            thumbnail_url: data["imageUrl"].as_str().map(|s| s.to_string()),
            webpage_url: format!("https://www.iqiyi.com/v_{}.html", video_id),
        })
    }

    /// Fetch video streams from iQiyi
    async fn fetch_video_streams(&self, video_id: &str) -> Result<Vec<VideoStream>> {
        // In a real implementation, you would need to generate a valid authentication token
        // and use the iQiyi dash API to get the stream URLs
        // For simplicity, we'll create some placeholder streams
        
        // Create placeholder streams with different qualities
        let mut streams = Vec::new();
        
        // UltraHD stream
        streams.push(VideoStream {
            id: "4k".to_string(),
            url: format!("https://example.com/iqiyi/4k/{}.m3u8", video_id),
            quality: VideoQuality::UltraHD,
            format: VideoFormat::M3U8,
            width: Some(3840),
            height: Some(2160),
            bitrate: Some(15000000),
            codec: Some("H.265".to_string()),
            is_video: true,
            is_audio: true,
            size: None,
        });
        
        // FullHD stream
        streams.push(VideoStream {
            id: "1080p".to_string(),
            url: format!("https://example.com/iqiyi/1080p/{}.m3u8", video_id),
            quality: VideoQuality::FullHD,
            format: VideoFormat::M3U8,
            width: Some(1920),
            height: Some(1080),
            bitrate: Some(8000000),
            codec: Some("H.264".to_string()),
            is_video: true,
            is_audio: true,
            size: None,
        });
        
        // HD stream
        streams.push(VideoStream {
            id: "720p".to_string(),
            url: format!("https://example.com/iqiyi/720p/{}.m3u8", video_id),
            quality: VideoQuality::HD,
            format: VideoFormat::M3U8,
            width: Some(1280),
            height: Some(720),
            bitrate: Some(4000000),
            codec: Some("H.264".to_string()),
            is_video: true,
            is_audio: true,
            size: None,
        });
        
        // SD stream
        streams.push(VideoStream {
            id: "480p".to_string(),
            url: format!("https://example.com/iqiyi/480p/{}.m3u8", video_id),
            quality: VideoQuality::SD,
            format: VideoFormat::M3U8,
            width: Some(852),
            height: Some(480),
            bitrate: Some(2000000),
            codec: Some("H.264".to_string()),
            is_video: true,
            is_audio: true,
            size: None,
        });
        
        // Low quality stream
        streams.push(VideoStream {
            id: "360p".to_string(),
            url: format!("https://example.com/iqiyi/360p/{}.m3u8", video_id),
            quality: VideoQuality::Low,
            format: VideoFormat::M3U8,
            width: Some(640),
            height: Some(360),
            bitrate: Some(1000000),
            codec: Some("H.264".to_string()),
            is_video: true,
            is_audio: true,
            size: None,
        });
        
        Ok(streams)
    }
}

impl VideoPlatform for IQiyi {
    fn name(&self) -> String {
        "iQiyi".to_string()
    }

    fn is_url_supported(&self, url: &str) -> bool {
        IQIYI_URL_PATTERNS.iter().any(|pattern| url.contains(pattern))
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