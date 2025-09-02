use log::{debug, error, info, warn};
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use url::Url;
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, ACCEPT_LANGUAGE, ACCEPT_ENCODING, USER_AGENT, REFERER};

use crate::config::constants::BILIBILI_URL_PATTERNS;
use crate::downloader::dash_downloader::DashDownloader;
use crate::downloader::http_downloader::HttpDownloader;
use crate::downloader::m3u8_downloader::M3u8Downloader;
use crate::downloader::merger::VideoMerger;
use crate::models::error::{CrawlerError, Result};
use crate::models::platform::VideoPlatform;
use crate::models::video::{DownloadOptions, DownloadProgress, VideoFormat, VideoInfo, VideoQuality, VideoStream};
use crate::utils::http_utils::HttpClient;

pub struct Bilibili {
    http_client: HttpClient,
}

impl Bilibili {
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

    /// Extract video ID from Bilibili URL
    pub fn extract_video_id(&self, url: &str) -> Result<String> {
        // Handle b23.tv short URLs
        if url.contains("b23.tv") {
            // Resolve the short URL first
            let resolved_url = self.resolve_short_url(url)?;
            return self.extract_video_id(&resolved_url);
        }

        // Extract BV ID or AV ID
        let bv_regex = Regex::new(r"bilibili\.com/video/([BbAa][Vv][0-9a-zA-Z]+)").unwrap();
        if let Some(captures) = bv_regex.captures(url) {
            if let Some(id_match) = captures.get(1) {
                return Ok(id_match.as_str().to_string());
            }
        }

        // Extract from URL parameters
        if let Ok(parsed_url) = Url::parse(url) {
            if let Some(bvid) = parsed_url.query_pairs().find_map(|(key, value)| {
                if key == "bvid" || key == "aid" {
                    Some(value.to_string())
                } else {
                    None
                }
            }) {
                return Ok(bvid);
            }
        }

        Err(CrawlerError::ExtractionError(
            format!("Could not extract Bilibili video ID from URL: {}", url)
        ))
    }

    /// Resolve short URL to actual video URL
    fn resolve_short_url(&self, url: &str) -> Result<String> {
        let headers = self.create_browser_headers();
        let response = self.http_client.get_with_headers(url, Some(headers)).await?;
        let final_url = response.url().to_string();
        Ok(final_url)
    }

    /// Fetch video information from Bilibili
    async fn fetch_video_info(&self, video_id: &str) -> Result<VideoInfo> {
        // Determine if it's a BV ID or AV ID
        let is_bvid = video_id.to_uppercase().starts_with("BV");
        
        // Construct API URL
        let api_url = if is_bvid {
            format!("https://api.bilibili.com/x/web-interface/view?bvid={}", video_id)
        } else {
            format!("https://api.bilibili.com/x/web-interface/view?aid={}", video_id)
        };
        
        // Fetch video info from API
        let response = self.http_client.get(&api_url).await?;
        let json: Value = response.json().await.map_err(|e| {
            CrawlerError::JsonError(format!("Failed to parse Bilibili API response: {}", e))
        })?;
        
        // Check if the API returned an error
        if json["code"].as_i64() != Some(0) {
            let message = json["message"].as_str().unwrap_or("Unknown error");
            return Err(CrawlerError::ExtractionError(
                format!("Bilibili API error: {}", message)
            ));
        }
        
        // Extract basic video information
        let data = &json["data"];
        let title = data["title"].as_str().unwrap_or("Unknown Title").to_string();
        let author = data["owner"]["name"].as_str().unwrap_or("Unknown Author").to_string();
        let duration = data["duration"].as_i64().unwrap_or(0) as f64;
        
        // Fetch video streams
        let streams = self.fetch_video_streams(video_id).await?;
        
        Ok(VideoInfo {
            id: video_id.to_string(),
            title,
            author,
            duration,
            streams,
            thumbnail_url: data["pic"].as_str().map(|s| s.to_string()),
            webpage_url: if is_bvid {
                format!("https://www.bilibili.com/video/{}", video_id)
            } else {
                format!("https://www.bilibili.com/video/av{}", video_id)
            },
        })
    }

    /// Fetch video streams from Bilibili
    async fn fetch_video_streams(&self, video_id: &str) -> Result<Vec<VideoStream>> {
        // Determine if it's a BV ID or AV ID
        let is_bvid = video_id.to_uppercase().starts_with("BV");
        
        // Construct playurl API URL
        let playurl_api = if is_bvid {
            format!("https://api.bilibili.com/x/player/playurl?bvid={}&fnval=16&fnver=0&fourk=1", video_id)
        } else {
            format!("https://api.bilibili.com/x/player/playurl?aid={}&fnval=16&fnver=0&fourk=1", video_id)
        };
        
        // Fetch video streams from API
        let response = self.http_client.get(&playurl_api).await?;
        let json: Value = response.json().await.map_err(|e| {
            CrawlerError::JsonError(format!("Failed to parse Bilibili playurl API response: {}", e))
        })?;
        
        // Check if the API returned an error
        if json["code"].as_i64() != Some(0) {
            let message = json["message"].as_str().unwrap_or("Unknown error");
            return Err(CrawlerError::ExtractionError(
                format!("Bilibili playurl API error: {}", message)
            ));
        }
        
        let mut streams = Vec::new();
        let data = &json["data"];
        
        // Process DASH streams if available
        if let Some(dash) = data["dash"].as_object() {
            // Process video streams
            if let Some(videos) = data["dash"]["video"].as_array() {
                for (i, video) in videos.iter().enumerate() {
                    let id = format!("video_{}", i);
                    let url = video["baseUrl"].as_str().unwrap_or("").to_string();
                    if url.is_empty() {
                        continue;
                    }
                    
                    let codec = video["codecid"].as_i64().unwrap_or(0);
                    let codec_name = match codec {
                        7 => "AVC/H.264",
                        12 => "HEVC/H.265",
                        13 => "AV1",
                        _ => "Unknown",
                    };
                    
                    let width = video["width"].as_u64().unwrap_or(0) as u32;
                    let height = video["height"].as_u64().unwrap_or(0) as u32;
                    let bitrate = video["bandwidth"].as_u64().unwrap_or(0) as u32;
                    
                    // Determine quality based on height
                    let quality = match height {
                        h if h >= 2160 => VideoQuality::UltraHD,
                        h if h >= 1080 => VideoQuality::FullHD,
                        h if h >= 720 => VideoQuality::HD,
                        h if h >= 480 => VideoQuality::SD,
                        h if h >= 360 => VideoQuality::Low,
                        _ => VideoQuality::Lowest,
                    };
                    
                    // Determine format
                    let format = VideoFormat::MP4;
                    
                    streams.push(VideoStream {
                        id,
                        url,
                        quality,
                        format,
                        width: Some(width),
                        height: Some(height),
                        bitrate: Some(bitrate),
                        codec: Some(codec_name.to_string()),
                        is_video: true,
                        is_audio: false,
                        size: None,
                    });
                }
            }
            
            // Process audio streams
            if let Some(audios) = data["dash"]["audio"].as_array() {
                for (i, audio) in audios.iter().enumerate() {
                    let id = format!("audio_{}", i);
                    let url = audio["baseUrl"].as_str().unwrap_or("").to_string();
                    if url.is_empty() {
                        continue;
                    }
                    
                    let codec = audio["codecid"].as_i64().unwrap_or(0);
                    let codec_name = match codec {
                        0 => "AAC",
                        1 => "MP3",
                        2 => "AC3",
                        3 => "DTS",
                        _ => "Unknown",
                    };
                    
                    let bitrate = audio["bandwidth"].as_u64().unwrap_or(0) as u32;
                    
                    // Determine quality based on bitrate
                    let quality = match bitrate {
                        b if b >= 320000 => VideoQuality::FullHD, // High quality audio
                        b if b >= 192000 => VideoQuality::HD,     // Medium-high quality audio
                        b if b >= 128000 => VideoQuality::SD,     // Medium quality audio
                        _ => VideoQuality::Low,                   // Low quality audio
                    };
                    
                    streams.push(VideoStream {
                        id,
                        url,
                        quality,
                        format: VideoFormat::MP4,
                        width: None,
                        height: None,
                        bitrate: Some(bitrate),
                        codec: Some(codec_name.to_string()),
                        is_video: false,
                        is_audio: true,
                        size: None,
                    });
                }
            }
        } else {
            // Process legacy format (flv/mp4) if DASH is not available
            if let Some(durl) = data["durl"].as_array() {
                for (i, item) in durl.iter().enumerate() {
                    let id = format!("combined_{}", i);
                    let url = item["url"].as_str().unwrap_or("").to_string();
                    if url.is_empty() {
                        continue;
                    }
                    
                    let size = item["size"].as_u64();
                    
                    // Get quality information
                    let quality_id = data["quality"].as_u64().unwrap_or(0) as u32;
                    let (quality, width, height) = match quality_id {
                        120 => (VideoQuality::UltraHD, 3840, 2160), // 4K
                        116 => (VideoQuality::FullHD, 1920, 1080),  // 1080P60
                        80 => (VideoQuality::FullHD, 1920, 1080),   // 1080P
                        74 => (VideoQuality::HD, 1280, 720),        // 720P60
                        64 => (VideoQuality::HD, 1280, 720),        // 720P
                        32 => (VideoQuality::SD, 852, 480),         // 480P
                        16 => (VideoQuality::Low, 640, 360),        // 360P
                        _ => (VideoQuality::Lowest, 320, 240),      // 240P or lower
                    };
                    
                    streams.push(VideoStream {
                        id,
                        url,
                        quality,
                        format: VideoFormat::FLV,
                        width: Some(width),
                        height: Some(height),
                        bitrate: None,
                        codec: None,
                        is_video: true,
                        is_audio: true,
                        size,
                    });
                }
            }
        }
        
        if streams.is_empty() {
            return Err(CrawlerError::ExtractionError(
                format!("No streams found for Bilibili video: {}", video_id)
            ));
        }
        
        Ok(streams)
    }

    /// Download DASH streams (separate video and audio)
    async fn download_dash(
        &self,
        video_info: &VideoInfo,
        options: &DownloadOptions,
        output_path: &Path,
        progress_callback: Option<Box<dyn Fn(DownloadProgress) + Send + Sync>>,
    ) -> Result<PathBuf> {
        // Filter video and audio streams
        let video_streams: Vec<&VideoStream> = video_info.streams.iter().filter(|s| s.is_video).collect();
        let audio_streams: Vec<&VideoStream> = video_info.streams.iter().filter(|s| s.is_audio && !s.is_video).collect();
        
        if video_streams.is_empty() || audio_streams.is_empty() {
            return Err(CrawlerError::DownloadError(
                "No valid video or audio streams found for DASH download".to_string(),
            ));
        }
        
        // Select best video stream based on quality preference
        let video_stream = match options.preferred_quality {
            VideoQuality::Best => video_streams.iter().max_by_key(|s| {
                if let (Some(width), Some(height)) = (s.width, s.height) {
                    width * height
                } else {
                    0
                }
            }),
            VideoQuality::UltraHD => video_streams
                .iter()
                .filter(|s| s.quality == VideoQuality::UltraHD)
                .max_by_key(|s| s.bitrate.unwrap_or(0)),
            VideoQuality::FullHD => video_streams
                .iter()
                .filter(|s| s.quality <= VideoQuality::FullHD)
                .max_by_key(|s| {
                    if s.quality == VideoQuality::FullHD {
                        s.bitrate.unwrap_or(0) + 1000000 // Prioritize FullHD
                    } else {
                        s.bitrate.unwrap_or(0)
                    }
                }),
            VideoQuality::HD => video_streams
                .iter()
                .filter(|s| s.quality <= VideoQuality::HD)
                .max_by_key(|s| {
                    if s.quality == VideoQuality::HD {
                        s.bitrate.unwrap_or(0) + 1000000 // Prioritize HD
                    } else {
                        s.bitrate.unwrap_or(0)
                    }
                }),
            VideoQuality::SD => video_streams
                .iter()
                .filter(|s| s.quality <= VideoQuality::SD)
                .max_by_key(|s| {
                    if s.quality == VideoQuality::SD {
                        s.bitrate.unwrap_or(0) + 1000000 // Prioritize SD
                    } else {
                        s.bitrate.unwrap_or(0)
                    }
                }),
            VideoQuality::Low => video_streams
                .iter()
                .filter(|s| s.quality <= VideoQuality::Low)
                .max_by_key(|s| {
                    if s.quality == VideoQuality::Low {
                        s.bitrate.unwrap_or(0) + 1000000 // Prioritize Low
                    } else {
                        s.bitrate.unwrap_or(0)
                    }
                }),
            VideoQuality::Lowest => video_streams
                .iter()
                .min_by_key(|s| {
                    if let (Some(width), Some(height)) = (s.width, s.height) {
                        width * height
                    } else {
                        u32::MAX
                    }
                }),
        }.unwrap_or_else(|| video_streams.first().unwrap());
        
        // Select best audio stream (highest bitrate)
        let audio_stream = audio_streams
            .iter()
            .max_by_key(|s| s.bitrate.unwrap_or(0))
            .unwrap_or_else(|| audio_streams.first().unwrap());
        
        info!(
            "Selected video stream: {}x{} {}kbps",
            video_stream.width.unwrap_or(0),
            video_stream.height.unwrap_or(0),
            video_stream.bitrate.unwrap_or(0) / 1000
        );
        info!(
            "Selected audio stream: {}kbps",
            audio_stream.bitrate.unwrap_or(0) / 1000
        );
        
        // Create HTTP downloader
        let mut http_downloader = HttpDownloader::new(self.http_client.clone(), options.chunk_size.unwrap_or(1024 * 1024));
        
        // Set progress callback
        if let Some(callback) = progress_callback.clone() {
            http_downloader.set_progress_callback(move |progress| {
                callback(progress);
            });
        }
        
        // Create temporary directory for downloads
        let temp_dir = crate::utils::file_utils::create_temp_directory("bilibili_dash")?;
        
        // Download video stream
        let video_file = temp_dir.join("video.mp4");
        http_downloader.download(&video_stream.url, &video_file, options).await?;
        
        // Download audio stream
        let audio_file = temp_dir.join("audio.mp4");
        http_downloader.download(&audio_stream.url, &audio_file, options).await?;
        
        // Merge video and audio
        let ffmpeg_settings = crate::config::settings::FfmpegSettings {
            ffmpeg_path: options.ffmpeg_path.clone().unwrap_or_else(|| "ffmpeg".to_string()),
            ffprobe_path: options.ffprobe_path.clone().unwrap_or_else(|| "ffprobe".to_string()),
        };
        
        let mut merger = VideoMerger::new(ffmpeg_settings);
        
        // Set progress callback for merger
        if let Some(callback) = progress_callback {
            merger.set_progress_callback(move |progress| {
                callback(progress);
            });
        }
        
        let output_file = merger.merge_streams(&video_file, &audio_file, output_path, VideoFormat::MP4)?;
        
        // Clean up temporary files if needed
        if options.cleanup_temp_files {
            if let Err(e) = std::fs::remove_dir_all(&temp_dir) {
                warn!("Failed to remove temporary directory: {}", e);
            }
        }
        
        Ok(output_file)
    }

    /// Download combined stream (video and audio in one file)
    async fn download_combined(
        &self,
        video_info: &VideoInfo,
        options: &DownloadOptions,
        output_path: &Path,
        progress_callback: Option<Box<dyn Fn(DownloadProgress) + Send + Sync>>,
    ) -> Result<PathBuf> {
        // Filter combined streams (both video and audio)
        let combined_streams: Vec<&VideoStream> = video_info
            .streams
            .iter()
            .filter(|s| s.is_video && s.is_audio)
            .collect();
        
        if combined_streams.is_empty() {
            return Err(CrawlerError::DownloadError(
                "No combined streams found".to_string(),
            ));
        }
        
        // Select stream based on quality preference
        let stream = match options.preferred_quality {
            VideoQuality::Best => combined_streams.iter().max_by_key(|s| {
                if let (Some(width), Some(height)) = (s.width, s.height) {
                    width * height
                } else {
                    0
                }
            }),
            VideoQuality::UltraHD => combined_streams
                .iter()
                .filter(|s| s.quality == VideoQuality::UltraHD)
                .max_by_key(|s| s.bitrate.unwrap_or(0)),
            VideoQuality::FullHD => combined_streams
                .iter()
                .filter(|s| s.quality <= VideoQuality::FullHD)
                .max_by_key(|s| {
                    if s.quality == VideoQuality::FullHD {
                        s.bitrate.unwrap_or(0) + 1000000 // Prioritize FullHD
                    } else {
                        s.bitrate.unwrap_or(0)
                    }
                }),
            VideoQuality::HD => combined_streams
                .iter()
                .filter(|s| s.quality <= VideoQuality::HD)
                .max_by_key(|s| {
                    if s.quality == VideoQuality::HD {
                        s.bitrate.unwrap_or(0) + 1000000 // Prioritize HD
                    } else {
                        s.bitrate.unwrap_or(0)
                    }
                }),
            VideoQuality::SD => combined_streams
                .iter()
                .filter(|s| s.quality <= VideoQuality::SD)
                .max_by_key(|s| {
                    if s.quality == VideoQuality::SD {
                        s.bitrate.unwrap_or(0) + 1000000 // Prioritize SD
                    } else {
                        s.bitrate.unwrap_or(0)
                    }
                }),
            VideoQuality::Low => combined_streams
                .iter()
                .filter(|s| s.quality <= VideoQuality::Low)
                .max_by_key(|s| {
                    if s.quality == VideoQuality::Low {
                        s.bitrate.unwrap_or(0) + 1000000 // Prioritize Low
                    } else {
                        s.bitrate.unwrap_or(0)
                    }
                }),
            VideoQuality::Lowest => combined_streams
                .iter()
                .min_by_key(|s| {
                    if let (Some(width), Some(height)) = (s.width, s.height) {
                        width * height
                    } else {
                        u32::MAX
                    }
                }),
        }.unwrap_or_else(|| combined_streams.first().unwrap());
        
        info!(
            "Selected combined stream: {}x{} {}kbps",
            stream.width.unwrap_or(0),
            stream.height.unwrap_or(0),
            stream.bitrate.unwrap_or(0) / 1000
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

impl VideoPlatform for Bilibili {
    fn name(&self) -> String {
        "Bilibili".to_string()
    }

    fn is_url_supported(&self, url: &str) -> bool {
        BILIBILI_URL_PATTERNS.iter().any(|pattern| url.contains(pattern))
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
        // Check if we have separate video and audio streams (DASH)
        let has_dash = video_info.streams.iter().any(|s| s.is_video && !s.is_audio) &&
                      video_info.streams.iter().any(|s| !s.is_video && s.is_audio);
        
        if has_dash {
            self.download_dash(video_info, options, output_path, progress_callback).await
        } else {
            self.download_combined(video_info, options, output_path, progress_callback).await
        }
    }
}