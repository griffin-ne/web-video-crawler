use async_trait::async_trait;
use log::{debug, error, info, warn};
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use url::Url;
use reqwest::header::{HeaderMap, HeaderValue, USER_AGENT, ACCEPT, ACCEPT_LANGUAGE, ACCEPT_ENCODING};

use crate::config::constants;
use crate::downloader::{DashDownloader, HttpDownloader, VideoMerger};
use crate::models::error::{CrawlerError, Result};
use crate::models::platform::VideoPlatform;
use crate::models::video::{DownloadOptions, DownloadResult, PlatformType, VideoFormat, VideoInfo, VideoQuality, VideoStream};
use crate::utils::http_utils::HttpClient;

pub struct YouTube {
    http_client: HttpClient,
}

impl YouTube {
    pub fn new(http_client: HttpClient) -> Self {
        Self { http_client }
    }

    /// Extract video ID from YouTube URL
    fn extract_video_id(&self, url: &str) -> Result<String> {
        // Regular expression patterns for different YouTube URL formats
        let patterns = [
            // Standard watch URL: https://www.youtube.com/watch?v=VIDEO_ID
            r"(?:youtube\.com/watch\?v=|youtu\.be/)([\w-]{11})(?:&|\?|$)",
            // Short URL: https://youtu.be/VIDEO_ID
            r"youtu\.be/([\w-]{11})(?:\?|$)",
            // Embed URL: https://www.youtube.com/embed/VIDEO_ID
            r"youtube\.com/embed/([\w-]{11})(?:\?|$)",
            // Mobile URL: https://m.youtube.com/watch?v=VIDEO_ID
            r"m\.youtube\.com/watch\?v=([\w-]{11})(?:&|\?|$)",
        ];

        for pattern in patterns {
            if let Some(captures) = Regex::new(pattern).unwrap().captures(url) {
                if let Some(id) = captures.get(1) {
                    return Ok(id.as_str().to_string());
                }
            }
        }

        Err(CrawlerError::ExtractionError(
            format!("Could not extract YouTube video ID from URL: {}", url)
        ))
    }

    /// Create headers to simulate a real browser request
    fn create_browser_headers(&self) -> HeaderMap {
        let mut headers = HeaderMap::new();
        
        // 添加常见的浏览器请求头
        headers.insert(ACCEPT, HeaderValue::from_static("text/html,application/xhtml+xml,application/xml;q=0.9,image/webp,*/*;q=0.8"));
        headers.insert(ACCEPT_LANGUAGE, HeaderValue::from_static("en-US,en;q=0.5"));
        headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("gzip, deflate, br"));
        
        headers
    }

    /// Fetch video info from YouTube
    async fn fetch_video_info(&self, video_id: &str) -> Result<Value> {
        // First, fetch the watch page to get the initial data
        let watch_url = format!("https://www.youtube.com/watch?v={}", video_id);
        let headers = self.create_browser_headers();
        let response = self.http_client.get_with_headers(&watch_url, Some(headers)).await?;
        let html = response.text().await.map_err(|e| {
            CrawlerError::DownloadError(format!("Failed to get YouTube watch page: {}", e))
        })?;

        // Extract player_response from the HTML
        let player_response = self.extract_player_response(&html)?;

        // If we couldn't get the player_response, try the API
        if player_response.is_null() {
            return self.fetch_video_info_api(video_id).await;
        }

        Ok(player_response)
    }

    /// Extract player_response JSON from YouTube watch page HTML
    fn extract_player_response(&self, html: &str) -> Result<Value> {
        // Try to find the ytInitialPlayerResponse
        let re = Regex::new(r"ytInitialPlayerResponse\s*=\s*(\{.+?\})\s*;</script>").unwrap();
        if let Some(captures) = re.captures(html) {
            if let Some(json_str) = captures.get(1) {
                let json_str = json_str.as_str();
                return serde_json::from_str(json_str).map_err(|e| {
                    CrawlerError::JsonError(format!("Failed to parse player response: {}", e))
                });
            }
        }

        // Try to find it in another format
        let re = Regex::new(r"var\s+ytInitialPlayerResponse\s*=\s*(\{.+?\});\s*var").unwrap();
        if let Some(captures) = re.captures(html) {
            if let Some(json_str) = captures.get(1) {
                let json_str = json_str.as_str();
                return serde_json::from_str(json_str).map_err(|e| {
                    CrawlerError::JsonError(format!("Failed to parse player response: {}", e))
                });
            }
        }

        // If we couldn't find the player response, return an empty object
        Ok(serde_json::json!({}))
    }

    /// Fetch video info using YouTube API
    async fn fetch_video_info_api(&self, video_id: &str) -> Result<Value> {
        // This is a simplified version, in a real implementation you would use the YouTube Data API
        // with proper authentication
        let api_url = format!(
            "https://www.youtube.com/youtubei/v1/player?key=AIzaSyAO_FJ2SlqU8Q4STEHLGCilw_Y9_11qcW8&videoId={}",
            video_id
        );

        let payload = serde_json::json!({
            "context": {
                "client": {
                    "clientName": "WEB",
                    "clientVersion": "2.20210721.00.00",
                    "hl": "en"
                }
            },
            "videoId": video_id
        });

        // 创建更真实的请求头
        let mut headers = self.create_browser_headers();
        headers.insert("X-Youtube-Client-Name", HeaderValue::from_static("1"));
        headers.insert("X-Youtube-Client-Version", HeaderValue::from_static("2.20210721.00.00"));
        headers.insert("Content-Type", HeaderValue::from_static("application/json"));

        let response = self.http_client.post_with_headers(&api_url, Some(payload.to_string()), Some(headers)).await?;
        let json = response.json::<Value>().await.map_err(|e| {
            CrawlerError::JsonError(format!("Failed to parse YouTube API response: {}", e))
        })?;

        Ok(json)
    }

    /// Parse video streams from player response
    fn parse_streams(&self, player_response: &Value) -> Result<(Vec<VideoStream>, VideoInfo)> {
        let mut streams = Vec::new();
        let mut video_info = VideoInfo {
            id: "".to_string(),
            title: "".to_string(),
            description: None,
            thumbnail_url: None,
            duration: None,
            author: None,
            platform: PlatformType::YouTube,
            url: "".to_string(),
            streams: Vec::new(),
            upload_date: None,
            view_count: None,
            like_count: None,
            webpage_url: "".to_string(),
        };

        // Extract basic video info
        if let Some(video_details) = player_response.get("videoDetails") {
            video_info.id = video_details.get("videoId").and_then(|v| v.as_str()).unwrap_or("").to_string();
            video_info.title = video_details.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string();
            video_info.description = video_details.get("shortDescription").and_then(|v| v.as_str()).map(|s| s.to_string());
            
            if let Some(author) = video_details.get("author") {
                video_info.author = Some(author.as_str().unwrap_or("").to_string());
            }
            
            if let Some(duration_str) = video_details.get("lengthSeconds").and_then(|v| v.as_str()) {
                video_info.duration = duration_str.parse::<u64>().ok();
            }
            
            if let Some(view_count_str) = video_details.get("viewCount").and_then(|v| v.as_str()) {
                video_info.view_count = view_count_str.parse::<u64>().ok();
            }
            
            // Extract thumbnail
            if let Some(thumbnails) = video_details.get("thumbnail").and_then(|t| t.get("thumbnails")).and_then(|t| t.as_array()) {
                if let Some(first_thumbnail) = thumbnails.first() {
                    if let Some(url) = first_thumbnail.get("url").and_then(|u| u.as_str()) {
                        video_info.thumbnail_url = Some(url.to_string());
                    }
                }
            }
        }

        // Parse streaming data
        if let Some(streaming_data) = player_response.get("streamingData") {
            // Parse formats (progressive - contains both audio and video)
            if let Some(formats) = streaming_data.get("formats").and_then(|f| f.as_array()) {
                for format in formats {
                    if let Some(stream) = self.parse_stream_format(format, false) {
                        streams.push(stream);
                    }
                }
            }
            
            // Parse adaptive formats (separate audio and video)
            if let Some(adaptive_formats) = streaming_data.get("adaptiveFormats").and_then(|f| f.as_array()) {
                for format in adaptive_formats {
                    if let Some(stream) = self.parse_stream_format(format, true) {
                        streams.push(stream);
                    }
                }
            }
        }

        video_info.streams = streams;
        Ok((video_info.streams.clone(), video_info))
    }

    /// Parse individual stream format
    fn parse_stream_format(&self, format: &Value, is_adaptive: bool) -> Option<VideoStream> {
        let url = format.get("url").and_then(|u| u.as_str())?.to_string();
        
        let mime_type = format.get("mimeType").and_then(|m| m.as_str()).unwrap_or("unknown").to_string();
        let is_video = mime_type.contains("video");
        let is_audio = mime_type.contains("audio");
        
        let quality = if let Some(quality_label) = format.get("qualityLabel").and_then(|q| q.as_str()) {
            // 根据质量标签确定视频质量
            if quality_label.contains("144p") {
                VideoQuality::Low
            } else if quality_label.contains("240p") || quality_label.contains("360p") {
                VideoQuality::Medium
            } else if quality_label.contains("480p") || quality_label.contains("720p") {
                VideoQuality::High
            } else if quality_label.contains("1080p") {
                VideoQuality::UltraHigh
            } else {
                VideoQuality::High
            }
        } else {
            VideoQuality::Medium
        };
        
        let resolution = if let (Some(width), Some(height)) = (
            format.get("width").and_then(|w| w.as_u64()),
            format.get("height").and_then(|h| h.as_u64())
        ) {
            Some((width as u32, height as u32))
        } else {
            None
        };
        
        let bitrate = format.get("bitrate").and_then(|b| b.as_u64()).map(|b| b as u32);
        let size = format.get("contentLength").and_then(|s| s.as_str()).and_then(|s| s.parse::<u64>().ok());
        
        Some(VideoStream {
            url,
            quality,
            format: if mime_type.contains("mp4") {
                VideoFormat::MP4
            } else if mime_type.contains("webm") {
                VideoFormat::WebM
            } else {
                VideoFormat::Other(mime_type)
            },
            is_audio_only: is_audio && !is_video,
            is_video_only: is_video && !is_audio,
            resolution,
            bitrate,
            size,
            // Add missing fields
            width: resolution.map(|(w, _)| w),
            height: resolution.map(|(_, h)| h),
            codec: None, // TODO: extract from format if needed
            is_video,
            is_audio,
        })
    }
}

#[async_trait]
impl VideoPlatform for YouTube {
    fn name(&self) -> &'static str {
        "YouTube"
    }

    fn is_url_supported(&self, url: &str) -> bool {
        constants::YOUTUBE_URL_PATTERN.is_match(url)
    }

    async fn extract_video_info(&self, url: &str) -> Result<VideoInfo> {
        // Extract video ID from URL
        let video_id = self.extract_video_id(url)?;
        info!("Extracting info for YouTube video ID: {}", video_id);

        // Fetch video info
        let player_response = self.fetch_video_info(&video_id).await?;

        // Parse streams and video info
        let (_, video_info) = self.parse_streams(&player_response)?;

        Ok(video_info)
    }

    async fn download_video(
        &self,
        url: &str,
        output_path: &Path,
        options: &DownloadOptions,
    ) -> Result<DownloadResult> {
        // Extract video ID from URL
        let video_id = self.extract_video_id(url)?;
        info!("Downloading YouTube video ID: {}", video_id);

        // Fetch video info
        let player_response = self.fetch_video_info(&video_id).await?;

        // Parse streams
        let (streams, video_info) = self.parse_streams(&player_response)?;

        // Check if we have any streams
        if streams.is_empty() {
            return Err(CrawlerError::ExtractionError(
                "No streams found for this video".to_string(),
            ));
        }

        // Determine if we need to use DASH (separate audio and video)
        let has_dash = streams.iter().any(|s| !s.is_audio_only && s.is_video_only);

        if has_dash {
            // Use DASH downloader for separate audio and video streams
            self.download_dash(&streams, output_path, options, &video_info).await
        } else {
            // Use HTTP downloader for combined streams
            self.download_combined(&streams, output_path, options, &video_info).await
        }
    }
}

impl YouTube {
    /// Download video using DASH (separate audio and video streams)
    async fn download_dash(
        &self,
        streams: &[VideoStream],
        output_path: &Path,
        options: &DownloadOptions,
        video_info: &VideoInfo,
    ) -> Result<DownloadResult> {
        // Filter video and audio streams
        let video_streams: Vec<&VideoStream> = streams
            .iter()
            .filter(|s| s.is_video && !s.is_audio)
            .collect();

        let audio_streams: Vec<&VideoStream> = streams
            .iter()
            .filter(|s| s.is_audio && !s.is_video)
            .collect();

        if video_streams.is_empty() || audio_streams.is_empty() {
            return Err(CrawlerError::ExtractionError(
                "Could not find separate video and audio streams".to_string(),
            ));
        }

        // Select best video stream based on quality preference
        let video_stream = match options.preferred_quality {
            VideoQuality::Best | VideoQuality::UltraHD => video_streams
                .iter()
                .max_by_key(|s| s.height)
                .unwrap(),
            VideoQuality::FullHD => video_streams
                .iter()
                .filter(|s| s.height <= 1080)
                .max_by_key(|s| s.height)
                .unwrap_or(
                    video_streams
                        .iter()
                        .min_by_key(|s| {
                            let h = s.height;
                            if h >= 1080 {
                                h - 1080
                            } else {
                                1080 - h
                            }
                        })
                        .unwrap(),
                ),
            VideoQuality::HD => video_streams
                .iter()
                .filter(|s| s.height <= 720)
                .max_by_key(|s| s.height)
                .unwrap_or(
                    video_streams
                        .iter()
                        .min_by_key(|s| {
                            let h = s.height;
                            if h >= 720 {
                                h - 720
                            } else {
                                720 - h
                            }
                        })
                        .unwrap(),
                ),
            VideoQuality::SD => video_streams
                .iter()
                .filter(|s| s.height <= 480)
                .max_by_key(|s| s.height)
                .unwrap_or(
                    video_streams
                        .iter()
                        .min_by_key(|s| {
                            let h = s.height;
                            if h >= 480 {
                                h - 480
                            } else {
                                480 - h
                            }
                        })
                        .unwrap(),
                ),
            VideoQuality::Low => video_streams
                .iter()
                .filter(|s| s.height <= 360)
                .max_by_key(|s| s.height)
                .unwrap_or(
                    video_streams
                        .iter()
                        .min_by_key(|s| {
                            let h = s.height;
                            if h >= 360 {
                                h - 360
                            } else {
                                360 - h
                            }
                        })
                        .unwrap(),
                ),
            VideoQuality::Lowest => video_streams
                .iter()
                .min_by_key(|s| s.height)
                .unwrap(),
        };

        // Select best audio stream
        let audio_stream = audio_streams
            .iter()
            .max_by_key(|s| s.bitrate)
            .unwrap();

        info!(
            "Selected video stream: {}x{} {}kbps, {}",
            video_stream.width,
            video_stream.height,
            video_stream.bitrate / 1000,
            video_stream.codec
        );

        info!(
            "Selected audio stream: {}kbps, {}",
            audio_stream.bitrate / 1000,
            audio_stream.codec
        );

        // Create temporary directory for downloads
        let temp_dir = std::env::temp_dir().join(format!("youtube_{}", video_info.id));
        std::fs::create_dir_all(&temp_dir).map_err(|e| {
            CrawlerError::IoError(std::io::Error::new(
                std::io::ErrorKind::Other,
                format!("Failed to create temporary directory: {}", e),
            ))
        })?;

        // Download video stream
        let video_downloader = HttpDownloader::new(self.http_client.clone(), options.max_concurrent_downloads);
        let video_temp_path = temp_dir.join("video.mp4");
        let video_result = video_downloader
            .download(&video_stream.url, &video_temp_path, options)
            .await?;

        // Download audio stream
        let audio_downloader = HttpDownloader::new(self.http_client.clone(), options.max_concurrent_downloads);
        let audio_temp_path = temp_dir.join("audio.mp4");
        let audio_result = audio_downloader
            .download(&audio_stream.url, &audio_temp_path, options)
            .await?;

        // Merge video and audio
        let merger = VideoMerger::new(options.ffmpeg_settings.clone());
        let output_format = match options.preferred_format {
            VideoFormat::Auto => VideoFormat::MP4, // Default to MP4
            _ => options.preferred_format,
        };

        let merged_path = merger.merge_streams(
            &video_temp_path,
            &audio_temp_path,
            output_path,
            output_format,
        )?;

        // Clean up temporary files if requested
        if options.cleanup_temp_files {
            if let Err(e) = std::fs::remove_dir_all(&temp_dir) {
                warn!("Failed to remove temporary directory: {}", e);
            }
        }

        Ok(DownloadResult {
            output_path: merged_path,
            format: output_format,
            quality: video_stream.quality,
            size: video_result.size + audio_result.size,
            duration: video_info.duration,
        })
    }

    /// Download video using combined stream (video and audio in one stream)
    async fn download_combined(
        &self,
        streams: &[VideoStream],
        output_path: &Path,
        options: &DownloadOptions,
        video_info: &VideoInfo,
    ) -> Result<DownloadResult> {
        // Filter combined streams (both video and audio)
        let combined_streams: Vec<&VideoStream> = streams
            .iter()
            .filter(|s| s.is_video && s.is_audio)
            .collect();

        if combined_streams.is_empty() {
            return Err(CrawlerError::ExtractionError(
                "Could not find combined video and audio streams".to_string(),
            ));
        }

        // Select stream based on quality preference
        let stream = match options.preferred_quality {
            VideoQuality::Best | VideoQuality::UltraHD => combined_streams
                .iter()
                .max_by_key(|s| s.height)
                .unwrap(),
            VideoQuality::FullHD => combined_streams
                .iter()
                .filter(|s| s.height <= 1080)
                .max_by_key(|s| s.height)
                .unwrap_or(
                    combined_streams
                        .iter()
                        .min_by_key(|s| {
                            let h = s.height;
                            if h >= 1080 {
                                h - 1080
                            } else {
                                1080 - h
                            }
                        })
                        .unwrap(),
                ),
            VideoQuality::HD => combined_streams
                .iter()
                .filter(|s| s.height <= 720)
                .max_by_key(|s| s.height)
                .unwrap_or(
                    combined_streams
                        .iter()
                        .min_by_key(|s| {
                            let h = s.height;
                            if h >= 720 {
                                h - 720
                            } else {
                                720 - h
                            }
                        })
                        .unwrap(),
                ),
            VideoQuality::SD => combined_streams
                .iter()
                .filter(|s| s.height <= 480)
                .max_by_key(|s| s.height)
                .unwrap_or(
                    combined_streams
                        .iter()
                        .min_by_key(|s| {
                            let h = s.height;
                            if h >= 480 {
                                h - 480
                            } else {
                                480 - h
                            }
                        })
                        .unwrap(),
                ),
            VideoQuality::Low => combined_streams
                .iter()
                .filter(|s| s.height <= 360)
                .max_by_key(|s| s.height)
                .unwrap_or(
                    combined_streams
                        .iter()
                        .min_by_key(|s| {
                            let h = s.height;
                            if h >= 360 {
                                h - 360
                            } else {
                                360 - h
                            }
                        })
                        .unwrap(),
                ),
            VideoQuality::Lowest => combined_streams
                .iter()
                .min_by_key(|s| s.height)
                .unwrap(),
        };

        info!(
            "Selected combined stream: {}x{} {}kbps, {}",
            stream.width,
            stream.height,
            stream.bitrate / 1000,
            stream.codec
        );

        // Download the stream
        let downloader = HttpDownloader::new(self.http_client.clone(), options.max_concurrent_downloads);
        let result = downloader.download(&stream.url, output_path, options).await?;

        Ok(DownloadResult {
            output_path: output_path.to_path_buf(),
            format: stream.format,
            quality: stream.quality,
            size: result.size,
            duration: video_info.duration,
        })
    }
}