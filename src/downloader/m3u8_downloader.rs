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

use crate::models::error::{CrawlerError, Result};
use crate::models::video::{DownloadOptions, DownloadProgress, DownloadStatus};
use crate::utils::crypto_utils;
use crate::utils::file_utils::{ensure_directory_exists, create_temp_directory};
use crate::utils::http_utils::HttpClient;

pub struct M3u8Downloader {
    http_client: HttpClient,
    max_concurrent_downloads: usize,
    progress_callback: Option<Box<dyn Fn(DownloadProgress) + Send + Sync>>,
}

#[derive(Debug, Clone)]
struct Segment {
    url: String,
    index: usize,
    duration: f64,
    key: Option<SegmentKey>,
}

#[derive(Debug, Clone)]
struct SegmentKey {
    method: String,
    uri: Option<String>,
    iv: Option<Vec<u8>>,
    key_data: Option<Vec<u8>>,
}

impl M3u8Downloader {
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

    pub async fn download(&self, url: &str, output_path: &Path, options: &DownloadOptions) -> Result<PathBuf> {
        // Ensure output directory exists
        if let Some(parent) = output_path.parent() {
            ensure_directory_exists(parent)?;
        }

        // Create temporary directory for segments
        let temp_dir = create_temp_directory("m3u8_download")?;
        info!("Created temporary directory: {}", temp_dir.display());

        // Parse M3U8 playlist
        let (segments, total_duration) = self.parse_m3u8(url).await?;
        info!("Parsed M3U8 playlist: {} segments, total duration: {:.2}s", segments.len(), total_duration);

        // Download segments
        let downloaded_segments = self.download_segments(&segments, &temp_dir, options).await?;

        // Merge segments
        let output_file = self.merge_segments(&downloaded_segments, output_path)?;
        info!("Merged segments into: {}", output_file.display());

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

    async fn parse_m3u8(&self, url: &str) -> Result<(Vec<Segment>, f64)> {
        let response = self.http_client.get(url).await?;
        let content = response.text().await.map_err(|e| {
            CrawlerError::DownloadError(format!("Failed to get M3U8 content: {}", e))
        })?;

        let base_url = Url::parse(url).map_err(|e| {
            CrawlerError::UrlParseError(format!("Failed to parse URL: {}", e))
        })?;

        let mut segments = Vec::new();
        let mut total_duration = 0.0;
        let mut current_duration = 3.0; // Default segment duration
        let mut current_key: Option<SegmentKey> = None;

        let lines: Vec<&str> = content.lines().collect();
        let mut i = 0;

        if !content.contains("#EXTM3U") {
            return Err(CrawlerError::ExtractionError("Invalid M3U8 format".to_string()));
        }

        // Check if this is a master playlist
        if content.contains("#EXT-X-STREAM-INF") {
            // This is a master playlist, find the best quality stream
            let mut best_bandwidth = 0;
            let mut best_stream_url = None;

            while i < lines.len() {
                let line = lines[i].trim();
                i += 1;

                if line.starts_with("#EXT-X-STREAM-INF") {
                    // Parse bandwidth
                    let bandwidth_regex = Regex::new(r"BANDWIDTH=(\d+)").unwrap();
                    if let Some(captures) = bandwidth_regex.captures(line) {
                        if let Some(bandwidth_str) = captures.get(1) {
                            if let Ok(bandwidth) = bandwidth_str.as_str().parse::<u32>() {
                                if bandwidth > best_bandwidth {
                                    best_bandwidth = bandwidth;
                                    if i < lines.len() {
                                        best_stream_url = Some(lines[i].trim());
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if let Some(stream_url) = best_stream_url {
                let stream_url = if stream_url.starts_with("http") {
                    stream_url.to_string()
                } else {
                    let stream_url = Url::options()
                        .base_url(Some(&base_url))
                        .parse(stream_url)
                        .map_err(|e| {
                            CrawlerError::UrlParseError(format!("Failed to parse stream URL: {}", e))
                        })?
                        .to_string();
                    stream_url
                };

                info!("Found master playlist, using best quality stream: {}", stream_url);
                return self.parse_m3u8(&stream_url).await;
            } else {
                return Err(CrawlerError::ExtractionError(
                    "Failed to find a valid stream in master playlist".to_string(),
                ));
            }
        }

        // Parse media playlist
        i = 0;
        while i < lines.len() {
            let line = lines[i].trim();
            i += 1;

            if line.starts_with("#EXTINF:") {
                // Parse duration
                let duration_regex = Regex::new(r"#EXTINF:(\d+(?:\.\d+)?)").unwrap();
                if let Some(captures) = duration_regex.captures(line) {
                    if let Some(duration_str) = captures.get(1) {
                        if let Ok(duration) = duration_str.as_str().parse::<f64>() {
                            current_duration = duration;
                        }
                    }
                }

                // Get segment URL
                if i < lines.len() {
                    let segment_url = lines[i].trim();
                    if !segment_url.starts_with("#") {
                        let full_url = if segment_url.starts_with("http") {
                            segment_url.to_string()
                        } else {
                            let segment_url = Url::options()
                                .base_url(Some(&base_url))
                                .parse(segment_url)
                                .map_err(|e| {
                                    CrawlerError::UrlParseError(format!(
                                        "Failed to parse segment URL: {}",
                                        e
                                    ))
                                })?
                                .to_string();
                            segment_url
                        };

                        segments.push(Segment {
                            url: full_url,
                            index: segments.len(),
                            duration: current_duration,
                            key: current_key.clone(),
                        });

                        total_duration += current_duration;
                        i += 1;
                    }
                }
            } else if line.starts_with("#EXT-X-KEY") {
                // Parse encryption key
                let method_regex = Regex::new(r"METHOD=([^,\s]+)").unwrap();
                let uri_regex = Regex::new(r#"URI="([^"]+)""#).unwrap();
                let iv_regex = Regex::new(r"IV=0x([0-9a-fA-F]+)").unwrap();

                let method = if let Some(captures) = method_regex.captures(line) {
                    captures.get(1).map_or("NONE", |m| m.as_str())
                } else {
                    "NONE"
                };

                if method != "NONE" {
                    let uri = uri_regex.captures(line).and_then(|c| {
                        c.get(1).map(|m| {
                            let uri = m.as_str();
                            if uri.starts_with("http") {
                                uri.to_string()
                            } else {
                                Url::options()
                                    .base_url(Some(&base_url))
                                    .parse(uri)
                                    .map_or_else(|_| uri.to_string(), |u| u.to_string())
                            }
                        })
                    });

                    let iv = iv_regex.captures(line).and_then(|c| {
                        c.get(1).map(|m| {
                            let hex = m.as_str();
                            (0..hex.len())
                                .step_by(2)
                                .map(|i| {
                                    u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0)
                                })
                                .collect::<Vec<u8>>()
                        })
                    });

                    // Download key if URI is present
                    let key_data = if let Some(uri) = &uri {
                        match self.download_key(uri).await {
                            Ok(data) => Some(data),
                            Err(e) => {
                                warn!("Failed to download key: {}", e);
                                None
                            }
                        }
                    } else {
                        None
                    };

                    current_key = Some(SegmentKey {
                        method: method.to_string(),
                        uri,
                        iv,
                        key_data,
                    });
                } else {
                    current_key = None;
                }
            }
        }

        Ok((segments, total_duration))
    }

    async fn download_key(&self, url: &str) -> Result<Vec<u8>> {
        let response = self.http_client.get(url).await?;
        let bytes = response.bytes().await.map_err(|e| {
            CrawlerError::DownloadError(format!("Failed to download key: {}", e))
        })?;

        Ok(bytes.to_vec())
    }

    async fn download_segments(
        &self,
        segments: &[Segment],
        temp_dir: &Path,
        options: &DownloadOptions,
    ) -> Result<Vec<PathBuf>> {
        let total_segments = segments.len();
        let semaphore = Arc::new(Semaphore::new(self.max_concurrent_downloads));
        let downloaded = Arc::new(Mutex::new(0));
        let total_duration: f64 = segments.iter().map(|s| s.duration).sum();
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

        let mut download_tasks = Vec::new();

        for segment in segments {
            let permit = semaphore.clone().acquire_owned().await.unwrap();
            let segment = segment.clone();
            let temp_dir = temp_dir.to_path_buf();
            let http_client = self.http_client.clone();
            let downloaded = downloaded.clone();
            let progress_callback = self.progress_callback.clone();
            let total_segments = total_segments;
            let start_time = start_time;

            let task = tokio::spawn(async move {
                let result = download_segment(&segment, &temp_dir, &http_client).await;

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
                result
            });

            download_tasks.push(task);
        }

        let results = join_all(download_tasks).await;
        let mut downloaded_segments = Vec::new();

        for (i, result) in results.into_iter().enumerate() {
            match result {
                Ok(Ok(path)) => downloaded_segments.push(path),
                Ok(Err(e)) => {
                    return Err(CrawlerError::DownloadError(format!(
                        "Failed to download segment {}: {}",
                        i, e
                    )));
                }
                Err(e) => {
                    return Err(CrawlerError::DownloadError(format!(
                        "Task for segment {} panicked: {}",
                        i, e
                    )));
                }
            }
        }

        // Sort segments by index
        downloaded_segments.sort_by(|a, b| {
            let a_name = a.file_name().unwrap().to_string_lossy();
            let b_name = b.file_name().unwrap().to_string_lossy();
            let a_index = a_name
                .strip_prefix("segment_")
                .and_then(|s| s.strip_suffix(".ts"))
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(0);
            let b_index = b_name
                .strip_prefix("segment_")
                .and_then(|s| s.strip_suffix(".ts"))
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(0);
            a_index.cmp(&b_index)
        });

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

        Ok(downloaded_segments)
    }

    fn merge_segments(&self, segment_paths: &[PathBuf], output_path: &Path) -> Result<PathBuf> {
        let mut output_file = File::create(output_path).map_err(|e| {
            CrawlerError::IoError(std::io::Error::new(
                std::io::ErrorKind::Other,
                format!("Failed to create output file: {}", e),
            ))
        })?;

        for segment_path in segment_paths {
            let mut segment_file = File::open(segment_path).map_err(|e| {
                CrawlerError::IoError(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("Failed to open segment file: {}", e),
                ))
            })?;

            let mut buffer = Vec::new();
            segment_file.read_to_end(&mut buffer).map_err(|e| {
                CrawlerError::IoError(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("Failed to read segment file: {}", e),
                ))
            })?;

            output_file.write_all(&buffer).map_err(|e| {
                CrawlerError::IoError(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("Failed to write to output file: {}", e),
                ))
            })?;
        }

        Ok(output_path.to_path_buf())
    }
}

async fn download_segment(
    segment: &Segment,
    temp_dir: &Path,
    http_client: &HttpClient,
) -> Result<PathBuf> {
    let segment_path = temp_dir.join(format!("segment_{:05}.ts", segment.index));

    // Download segment
    let response = http_client.get(&segment.url).await?;
    let mut segment_data = response.bytes().await.map_err(|e| {
        CrawlerError::DownloadError(format!("Failed to download segment: {}", e))
    })?;

    // Decrypt segment if needed
    if let Some(key) = &segment.key {
        if key.method == "AES-128" {
            if let Some(key_data) = &key.key_data {
                // Get IV (either from the key or use segment index)
                let iv = if let Some(iv) = &key.iv {
                    iv.clone()
                } else {
                    // Use segment index as IV (16 bytes)
                    let mut iv = vec![0u8; 16];
                    let index_bytes = (segment.index as u32).to_be_bytes();
                    iv[12..].copy_from_slice(&index_bytes);
                    iv
                };

                // Decrypt segment
                segment_data = decrypt_segment(segment_data.to_vec(), key_data, &iv)?;
            }
        }
    }

    // Write segment to file
    let mut file = File::create(&segment_path).map_err(|e| {
        CrawlerError::IoError(std::io::Error::new(
            std::io::ErrorKind::Other,
            format!("Failed to create segment file: {}", e),
        ))
    })?;

    file.write_all(&segment_data).map_err(|e| {
        CrawlerError::IoError(std::io::Error::new(
            std::io::ErrorKind::Other,
            format!("Failed to write segment file: {}", e),
        ))
    })?;

    Ok(segment_path)
}

fn decrypt_segment(data: Vec<u8>, key: &[u8], iv: &[u8]) -> Result<bytes::Bytes> {
    // This is a placeholder for actual decryption logic
    // In a real implementation, you would use a crypto library to decrypt the data
    // For example, using the 'aes' crate or 'openssl'
    
    // For now, we'll just return the original data
    // TODO: Implement actual AES-128 decryption
    warn!("AES-128 decryption not implemented yet, returning original data");
    Ok(bytes::Bytes::from(data))
}