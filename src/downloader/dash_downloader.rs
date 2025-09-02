use futures::future::join_all;
use log::{debug, error, info, warn};
use regex::Regex;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use tokio::time::sleep;
use url::Url;
use serde_json::Value;

use crate::models::error::{CrawlerError, Result};
use crate::models::video::{DownloadOptions, DownloadProgress, DownloadStatus, VideoQuality};
use crate::utils::file_utils::{ensure_directory_exists, create_temp_directory};
use crate::utils::http_utils::HttpClient;

pub struct DashDownloader {
    http_client: HttpClient,
    max_concurrent_downloads: usize,
    progress_callback: Option<Box<dyn Fn(DownloadProgress) + Send + Sync>>,
}

#[derive(Debug, Clone)]
struct DashSegment {
    url: String,
    index: usize,
    start_time: f64,
    duration: f64,
    size: Option<u64>,
}

#[derive(Debug, Clone)]
struct DashStream {
    id: String,
    mime_type: String,
    codecs: String,
    bandwidth: u64,
    width: Option<u32>,
    height: Option<u32>,
    frame_rate: Option<f64>,
    segments: Vec<DashSegment>,
    initialization_url: Option<String>,
    is_video: bool,
    quality: VideoQuality,
}

impl DashDownloader {
    pub fn new(http_client: HttpClient, max_concurrent_downloads: usize) -> Self {
        Self {
            http_client,
            max_concurrent_downloads,
            progress_callback: None,
        }
    }

    pub fn set_progress_callback<F>(&mut self, callback: F)
    where
        F: Fn(DownloadProgress) + Send + Sync + 'static,
    {
        self.progress_callback = Some(Box::new(callback));
    }

    pub async fn download(
        &self,
        url: &str,
        output_path: &Path,
        options: &DownloadOptions,
    ) -> Result<PathBuf> {
        // Ensure output directory exists
        if let Some(parent) = output_path.parent() {
            ensure_directory_exists(parent)?;
        }

        // Create temporary directory for segments
        let temp_dir = create_temp_directory("dash_download")?;
        info!("Created temporary directory: {}", temp_dir.display());

        // Parse DASH manifest
        let streams = self.parse_dash_manifest(url).await?;
        info!("Parsed DASH manifest: {} streams", streams.len());

        // Select best video and audio streams based on options
        let (video_stream, audio_stream) = self.select_streams(&streams, options)?;
        info!(
            "Selected video stream: {}x{} {}kbps, codec: {}",
            video_stream.width.unwrap_or(0),
            video_stream.height.unwrap_or(0),
            video_stream.bandwidth / 1000,
            video_stream.codecs
        );
        info!(
            "Selected audio stream: {}kbps, codec: {}",
            audio_stream.bandwidth / 1000,
            audio_stream.codecs
        );

        // Download video and audio streams
        let video_file = self
            .download_stream(&video_stream, &temp_dir.join("video"), options)
            .await?;
        let audio_file = self
            .download_stream(&audio_stream, &temp_dir.join("audio"), options)
            .await?;

        // Merge video and audio
        let output_file = self.merge_streams(&video_file, &audio_file, output_path)?;
        info!("Merged streams into: {}", output_file.display());

        // Clean up temporary directory
        if options.cleanup_temp_files {
            if let Err(e) = fs::remove_dir_all(&temp_dir) {
                warn!("Failed to remove temporary directory: {}", e);
            } else {
                debug!("Removed temporary directory: {}", temp_dir.display());
            }
        }

        Ok(output_file)
    }

    async fn parse_dash_manifest(&self, url: &str) -> Result<Vec<DashStream>> {
        let response = self.http_client.get(url).await?;
        let content = response.text().await.map_err(|e| {
            CrawlerError::DownloadError(format!("Failed to get DASH manifest: {}", e))
        })?;

        let base_url = Url::parse(url).map_err(|e| {
            CrawlerError::UrlParseError(format!("Failed to parse URL: {}", e))
        })?;

        // Check if this is XML or JSON
        if content.trim().starts_with("<") {
            // XML format
            self.parse_dash_xml(&content, &base_url)
        } else {
            // Assume JSON format
            self.parse_dash_json(&content, &base_url)
        }
    }

    fn parse_dash_xml(&self, content: &str, base_url: &Url) -> Result<Vec<DashStream>> {
        // This is a simplified XML parser for DASH manifests
        // In a real implementation, you would use a proper XML parser

        let mut streams = Vec::new();

        // Extract AdaptationSet elements (video and audio streams)
        let adaptation_set_regex = Regex::new(r"<AdaptationSet[^>]*>([\s\S]*?)</AdaptationSet>").unwrap();
        for adaptation_set_match in adaptation_set_regex.captures_iter(content) {
            if let Some(adaptation_set) = adaptation_set_match.get(1) {
                let adaptation_set_content = adaptation_set.as_str();

                // Determine if this is video or audio
                let is_video = adaptation_set_content.contains("video") || adaptation_set_content.contains("video/mp4");

                // Extract Representation elements (different quality levels)
                let representation_regex = Regex::new(r#"<Representation[^>]*id="([^"]+)"[^>]*>([\s\S]*?)</Representation>"#).unwrap();
                for representation_match in representation_regex.captures_iter(adaptation_set_content) {
                    if let (Some(id), Some(representation_content)) = (representation_match.get(1), representation_match.get(2)) {
                        let id = id.as_str().to_string();
                        let representation_content = representation_content.as_str();

                        // Extract attributes
                        let mime_type = extract_attribute(adaptation_set_content, "mimeType").or_else(|| {
                            extract_attribute(representation_content, "mimeType")
                        }).unwrap_or_else(|| if is_video { "video/mp4".to_string() } else { "audio/mp4".to_string() });

                        let codecs = extract_attribute(adaptation_set_content, "codecs").or_else(|| {
                            extract_attribute(representation_content, "codecs")
                        }).unwrap_or_default();

                        let bandwidth = extract_attribute(representation_content, "bandwidth")
                            .and_then(|s| s.parse::<u64>().ok())
                            .unwrap_or(0);

                        let width = extract_attribute(representation_content, "width")
                            .and_then(|s| s.parse::<u32>().ok());

                        let height = extract_attribute(representation_content, "height")
                            .and_then(|s| s.parse::<u32>().ok());

                        let frame_rate = extract_attribute(representation_content, "frameRate")
                            .and_then(|s| s.parse::<f64>().ok());

                        // Extract initialization segment
                        let initialization_url = extract_initialization_url(representation_content, base_url);

                        // Extract media segments
                        let segments = extract_segments(representation_content, base_url);

                        // Determine quality
                        let quality = if is_video {
                            match height {
                                Some(h) if h >= 2160 => VideoQuality::UltraHD,
                                Some(h) if h >= 1080 => VideoQuality::FullHD,
                                Some(h) if h >= 720 => VideoQuality::HD,
                                Some(h) if h >= 480 => VideoQuality::SD,
                                Some(h) if h >= 360 => VideoQuality::Low,
                                _ => VideoQuality::Lowest,
                            }
                        } else {
                            // For audio, use bandwidth to determine quality
                            match bandwidth {
                                b if b >= 192000 => VideoQuality::FullHD, // High quality audio
                                b if b >= 128000 => VideoQuality::HD,     // Medium quality audio
                                b if b >= 96000 => VideoQuality::SD,      // Standard quality audio
                                _ => VideoQuality::Low,                   // Low quality audio
                            }
                        };

                        streams.push(DashStream {
                            id,
                            mime_type,
                            codecs,
                            bandwidth,
                            width,
                            height,
                            frame_rate,
                            segments,
                            initialization_url,
                            is_video,
                            quality,
                        });
                    }
                }
            }
        }

        Ok(streams)
    }

    fn parse_dash_json(&self, content: &str, base_url: &Url) -> Result<Vec<DashStream>> {
        // Parse JSON
        let json: Value = serde_json::from_str(content).map_err(|e| {
            CrawlerError::JsonError(format!("Failed to parse DASH JSON: {}", e))
        })?;

        let mut streams = Vec::new();

        // Extract streams from JSON
        // This is a simplified parser for common JSON DASH formats
        // In a real implementation, you would handle more formats and edge cases

        if let Some(periods) = json.get("periods").and_then(|p| p.as_array()) {
            for period in periods {
                if let Some(adaptations) = period.get("adaptationSets").and_then(|a| a.as_array()) {
                    for adaptation in adaptations {
                        let is_video = adaptation.get("type").and_then(|t| t.as_str()) == Some("video");

                        if let Some(representations) = adaptation.get("representations").and_then(|r| r.as_array()) {
                            for representation in representations {
                                let id = representation.get("id").and_then(|i| i.as_str()).unwrap_or("").to_string();
                                let mime_type = representation.get("mimeType").and_then(|m| m.as_str())
                                    .unwrap_or_else(|| if is_video { "video/mp4" } else { "audio/mp4" })
                                    .to_string();
                                let codecs = representation.get("codecs").and_then(|c| c.as_str()).unwrap_or("").to_string();
                                let bandwidth = representation.get("bandwidth").and_then(|b| b.as_u64()).unwrap_or(0);
                                let width = representation.get("width").and_then(|w| w.as_u64()).map(|w| w as u32);
                                let height = representation.get("height").and_then(|h| h.as_u64()).map(|h| h as u32);
                                let frame_rate = representation.get("frameRate").and_then(|f| f.as_str())
                                    .and_then(|f| f.parse::<f64>().ok());

                                // Extract segments
                                let mut segments = Vec::new();
                                if let Some(segment_list) = representation.get("segments").and_then(|s| s.as_array()) {
                                    for (i, segment) in segment_list.iter().enumerate() {
                                        let url = segment.get("url").and_then(|u| u.as_str())
                                            .map(|u| resolve_url(u, base_url))
                                            .unwrap_or_default();
                                        let start_time = segment.get("start").and_then(|s| s.as_f64()).unwrap_or(0.0);
                                        let duration = segment.get("duration").and_then(|d| d.as_f64()).unwrap_or(0.0);
                                        let size = segment.get("size").and_then(|s| s.as_u64());

                                        segments.push(DashSegment {
                                            url,
                                            index: i,
                                            start_time,
                                            duration,
                                            size,
                                        });
                                    }
                                }

                                // Extract initialization URL
                                let initialization_url = representation.get("initializationUrl").and_then(|i| i.as_str())
                                    .map(|u| resolve_url(u, base_url));

                                // Determine quality
                                let quality = if is_video {
                                    match height {
                                        Some(h) if h >= 2160 => VideoQuality::UltraHD,
                                        Some(h) if h >= 1080 => VideoQuality::FullHD,
                                        Some(h) if h >= 720 => VideoQuality::HD,
                                        Some(h) if h >= 480 => VideoQuality::SD,
                                        Some(h) if h >= 360 => VideoQuality::Low,
                                        _ => VideoQuality::Lowest,
                                    }
                                } else {
                                    // For audio, use bandwidth to determine quality
                                    match bandwidth {
                                        b if b >= 192000 => VideoQuality::FullHD, // High quality audio
                                        b if b >= 128000 => VideoQuality::HD,     // Medium quality audio
                                        b if b >= 96000 => VideoQuality::SD,      // Standard quality audio
                                        _ => VideoQuality::Low,                   // Low quality audio
                                    }
                                };

                                streams.push(DashStream {
                                    id,
                                    mime_type,
                                    codecs,
                                    bandwidth,
                                    width,
                                    height,
                                    frame_rate,
                                    segments,
                                    initialization_url,
                                    is_video,
                                    quality,
                                });
                            }
                        }
                    }
                }
            }
        }

        Ok(streams)
    }

    fn select_streams(&self, streams: &[DashStream], options: &DownloadOptions) -> Result<(&DashStream, &DashStream)> {
        // Filter video and audio streams
        let video_streams: Vec<&DashStream> = streams.iter().filter(|s| s.is_video).collect();
        let audio_streams: Vec<&DashStream> = streams.iter().filter(|s| !s.is_video).collect();

        if video_streams.is_empty() || audio_streams.is_empty() {
            return Err(CrawlerError::ExtractionError(
                "No valid video or audio streams found".to_string(),
            ));
        }

        // Select video stream based on quality preference
        let video_stream = match options.preferred_quality {
            VideoQuality::Best | VideoQuality::UltraHD => video_streams
                .iter()
                .max_by_key(|s| s.height.unwrap_or(0))
                .unwrap(),
            VideoQuality::FullHD => video_streams
                .iter()
                .filter(|s| s.height.unwrap_or(0) <= 1080)
                .max_by_key(|s| s.height.unwrap_or(0))
                .unwrap_or(
                    video_streams
                        .iter()
                        .min_by_key(|s| {
                            let h = s.height.unwrap_or(0);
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
                .filter(|s| s.height.unwrap_or(0) <= 720)
                .max_by_key(|s| s.height.unwrap_or(0))
                .unwrap_or(
                    video_streams
                        .iter()
                        .min_by_key(|s| {
                            let h = s.height.unwrap_or(0);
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
                .filter(|s| s.height.unwrap_or(0) <= 480)
                .max_by_key(|s| s.height.unwrap_or(0))
                .unwrap_or(
                    video_streams
                        .iter()
                        .min_by_key(|s| {
                            let h = s.height.unwrap_or(0);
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
                .filter(|s| s.height.unwrap_or(0) <= 360)
                .max_by_key(|s| s.height.unwrap_or(0))
                .unwrap_or(
                    video_streams
                        .iter()
                        .min_by_key(|s| {
                            let h = s.height.unwrap_or(0);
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
                .min_by_key(|s| s.height.unwrap_or(0))
                .unwrap(),
        };

        // Select best audio stream
        let audio_stream = audio_streams
            .iter()
            .max_by_key(|s| s.bandwidth)
            .unwrap();

        Ok((video_stream, audio_stream))
    }

    async fn download_stream(
        &self,
        stream: &DashStream,
        output_dir: &Path,
        options: &DownloadOptions,
    ) -> Result<PathBuf> {
        // Ensure output directory exists
        ensure_directory_exists(output_dir)?;

        let output_file = output_dir.join(format!("{}.mp4", if stream.is_video { "video" } else { "audio" }));
        let mut output = File::create(&output_file).map_err(|e| {
            CrawlerError::IoError(std::io::Error::new(
                std::io::ErrorKind::Other,
                format!("Failed to create output file: {}", e),
            ))
        })?;

        // Download initialization segment if available
        if let Some(init_url) = &stream.initialization_url {
            let response = self.http_client.get(init_url).await?;
            let init_data = response.bytes().await.map_err(|e| {
                CrawlerError::DownloadError(format!("Failed to download initialization segment: {}", e))
            })?;

            output.write_all(&init_data).map_err(|e| {
                CrawlerError::IoError(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("Failed to write initialization segment: {}", e),
                ))
            })?;
        }

        // Download media segments
        let total_segments = stream.segments.len();
        let semaphore = Arc::new(Semaphore::new(self.max_concurrent_downloads));
        let downloaded = Arc::new(Mutex::new(0));
        let start_time = Instant::now();

        // Initialize progress
        if let Some(callback) = &self.progress_callback {
            callback(DownloadProgress {
                total_size: Some(total_segments as u64),
                downloaded: 0,
                speed: 0.0,
                eta: None,
                status: DownloadStatus::Initializing,
            });
        }

        let mut segment_data = Vec::new();
        for segment in &stream.segments {
            let permit = semaphore.clone().acquire_owned().await.unwrap();
            let segment = segment.clone();
            let http_client = self.http_client.clone();
            let downloaded = downloaded.clone();
            let progress_callback = self.progress_callback.clone();
            let total_segments = total_segments;
            let start_time = start_time;

            let response = http_client.get(&segment.url).await?;
            let segment_bytes = response.bytes().await.map_err(|e| {
                CrawlerError::DownloadError(format!("Failed to download segment: {}", e))
            })?;

            segment_data.push((segment.index, segment_bytes));

            // Update progress
            let mut downloaded_count = downloaded.lock().unwrap();
            *downloaded_count += 1;

            if let Some(callback) = &progress_callback {
                let elapsed = start_time.elapsed().as_secs_f64();
                let speed = if elapsed > 0.0 {
                    *downloaded_count as f64 / elapsed
                } else {
                    0.0
                };

                let remaining = total_segments - *downloaded_count;
                let eta = if speed > 0.0 {
                    Some(Duration::from_secs_f64(remaining as f64 / speed))
                } else {
                    None
                };

                callback(DownloadProgress {
                    total_size: Some(total_segments as u64),
                    downloaded: *downloaded_count as u64,
                    speed,
                    eta,
                    status: DownloadStatus::Downloading,
                });
            }

            drop(permit);
        }

        // Sort segments by index
        segment_data.sort_by_key(|(index, _)| *index);

        // Write segments to output file
        for (_, data) in segment_data {
            output.write_all(&data).map_err(|e| {
                CrawlerError::IoError(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("Failed to write segment data: {}", e),
                ))
            })?;
        }

        // Call progress callback with completed status
        if let Some(callback) = &self.progress_callback {
            callback(DownloadProgress {
                total_size: Some(total_segments as u64),
                downloaded: total_segments as u64,
                speed: 0.0,
                eta: None,
                status: DownloadStatus::Completed,
            });
        }

        Ok(output_file)
    }

    fn merge_streams(&self, video_file: &Path, audio_file: &Path, output_path: &Path) -> Result<PathBuf> {
        // In a real implementation, you would use FFmpeg to merge the streams
        // For now, we'll just use a placeholder

        // TODO: Implement actual FFmpeg merging
        warn!("FFmpeg merging not implemented yet, copying video file to output");

        // For now, just copy the video file to the output path
        fs::copy(video_file, output_path).map_err(|e| {
            CrawlerError::IoError(std::io::Error::new(
                std::io::ErrorKind::Other,
                format!("Failed to copy video file to output: {}", e),
            ))
        })?;

        Ok(output_path.to_path_buf())
    }
}

// Helper functions

fn extract_attribute(content: &str, name: &str) -> Option<String> {
    let regex = Regex::new(&format!(r#"{}="([^"]+)""#, name)).unwrap();
    regex.captures(content).and_then(|c| c.get(1).map(|m| m.as_str().to_string()))
}

fn extract_initialization_url(content: &str, base_url: &Url) -> Option<String> {
    let regex = Regex::new(r#"<Initialization[^>]*sourceURL="([^"]+)""#).unwrap();
    regex.captures(content).and_then(|c| {
        c.get(1).map(|m| {
            let url = m.as_str();
            resolve_url(url, base_url)
        })
    })
}

fn extract_segments(content: &str, base_url: &Url) -> Vec<DashSegment> {
    let mut segments = Vec::new();

    // Try to extract SegmentTimeline
    let timeline_regex = Regex::new(r"<SegmentTimeline>([\s\S]*?)</SegmentTimeline>").unwrap();
    if let Some(timeline_match) = timeline_regex.captures(content) {
        if let Some(timeline) = timeline_match.get(1) {
            let timeline_content = timeline.as_str();
            let s_regex = Regex::new(r#"<S[^>]*t="(\d+)"[^>]*d="(\d+)"[^>]*(?:r="(\d+)")?[^>]*/?>"#).unwrap();

            let mut index = 0;
            let mut current_time = 0.0;
            let timescale = extract_attribute(content, "timescale")
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(1.0);

            for s_match in s_regex.captures_iter(timeline_content) {
                let start_time = s_match.get(1).and_then(|m| m.as_str().parse::<f64>().ok()).unwrap_or(current_time) / timescale;
                let duration = s_match.get(2).and_then(|m| m.as_str().parse::<f64>().ok()).unwrap_or(0.0) / timescale;
                let repeat = s_match.get(3).and_then(|m| m.as_str().parse::<usize>().ok()).unwrap_or(0);

                current_time = start_time;

                // Generate segments
                for r in 0..=repeat {
                    let segment_time = start_time + (r as f64 * duration);
                    let segment_url = generate_segment_url(content, base_url, index, segment_time);

                    segments.push(DashSegment {
                        url: segment_url,
                        index,
                        start_time: segment_time,
                        duration,
                        size: None,
                    });

                    index += 1;
                    current_time += duration;
                }
            }
        }
    } else {
        // Try to extract SegmentList
        let segment_list_regex = Regex::new(r"<SegmentList[^>]*>([\s\S]*?)</SegmentList>").unwrap();
        if let Some(segment_list_match) = segment_list_regex.captures(content) {
            if let Some(segment_list) = segment_list_match.get(1) {
                let segment_list_content = segment_list.as_str();
                let segment_url_regex = Regex::new(r#"<SegmentURL[^>]*media="([^"]+)""#).unwrap();

                let duration = extract_attribute(content, "duration")
                    .and_then(|s| s.parse::<f64>().ok())
                    .unwrap_or(0.0);

                let timescale = extract_attribute(content, "timescale")
                    .and_then(|s| s.parse::<f64>().ok())
                    .unwrap_or(1.0);

                let segment_duration = duration / timescale;

                for (i, segment_url_match) in segment_url_regex.captures_iter(segment_list_content).enumerate() {
                    if let Some(segment_url) = segment_url_match.get(1) {
                        let url = segment_url.as_str();
                        let full_url = resolve_url(url, base_url);

                        segments.push(DashSegment {
                            url: full_url,
                            index: i,
                            start_time: i as f64 * segment_duration,
                            duration: segment_duration,
                            size: None,
                        });
                    }
                }
            }
        } else {
            // Try to extract SegmentTemplate
            let template_regex = Regex::new(r#"<SegmentTemplate[^>]*media="([^"]+)"[^>]*(?:initialization="([^"]+)")?[^>]*(?:duration="(\d+)")?[^>]*(?:timescale="(\d+)")?[^>]*(?:startNumber="(\d+)")?[^>]*>"#).unwrap();
            if let Some(template_match) = template_regex.captures(content) {
                if let Some(media_template) = template_match.get(1) {
                    let media_template = media_template.as_str();
                    let duration = template_match.get(3).and_then(|m| m.as_str().parse::<f64>().ok()).unwrap_or(0.0);
                    let timescale = template_match.get(4).and_then(|m| m.as_str().parse::<f64>().ok()).unwrap_or(1.0);
                    let start_number = template_match.get(5).and_then(|m| m.as_str().parse::<usize>().ok()).unwrap_or(1);

                    let segment_duration = duration / timescale;
                    let segment_count = 100; // Assume 100 segments, in a real implementation you would calculate this

                    for i in 0..segment_count {
                        let segment_number = start_number + i;
                        let segment_time = i as f64 * segment_duration;

                        // Replace $Number$ and $Time$ in template
                        let url = media_template
                            .replace("$Number$", &segment_number.to_string())
                            .replace("$Time$", &(segment_time * timescale).round().to_string());

                        let full_url = resolve_url(&url, base_url);

                        segments.push(DashSegment {
                            url: full_url,
                            index: i,
                            start_time: segment_time,
                            duration: segment_duration,
                            size: None,
                        });
                    }
                }
            }
        }
    }

    segments
}

fn generate_segment_url(content: &str, base_url: &Url, index: usize, time: f64) -> String {
    // Extract media template
    let template_regex = Regex::new(r#"<SegmentTemplate[^>]*media="([^"]+)""#).unwrap();
    if let Some(template_match) = template_regex.captures(content) {
        if let Some(media_template) = template_match.get(1) {
            let media_template = media_template.as_str();

            // Extract timescale
            let timescale = extract_attribute(content, "timescale")
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(1.0);

            // Replace $Number$ and $Time$ in template
            let url = media_template
                .replace("$Number$", &(index + 1).to_string())
                .replace("$Time$", &(time * timescale).round().to_string());

            return resolve_url(&url, base_url);
        }
    }

    // Fallback: generate a URL based on index
    format!("{}/segment_{}.m4s", base_url, index)
}

fn resolve_url(url: &str, base_url: &Url) -> String {
    if url.starts_with("http") {
        url.to_string()
    } else {
        Url::options()
            .base_url(Some(base_url))
            .parse(url)
            .map_or_else(|_| url.to_string(), |u| u.to_string())
    }
}