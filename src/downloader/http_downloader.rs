use futures::StreamExt;
use indicatif::{ProgressBar, ProgressStyle};
use log::{debug, error, info, warn};
use reqwest::header::{HeaderMap, HeaderValue, CONTENT_LENGTH, RANGE};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::time::sleep;

use crate::models::error::{CrawlerError, Result};
use crate::models::video::{DownloadOptions, DownloadProgress, DownloadStatus};
use crate::utils::http_utils::HttpClient;
use crate::utils::file_utils::{ensure_directory_exists, is_file_complete};

pub struct HttpDownloader {
    http_client: HttpClient,
    chunk_size: usize,
    progress_callback: Option<Box<dyn Fn(DownloadProgress) + Send + Sync>>,
}

impl HttpDownloader {
    pub fn new(http_client: HttpClient, chunk_size: usize) -> Self {
        Self {
            http_client,
            chunk_size,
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
        // Check if file already exists and is complete
        if output_path.exists() && !options.overwrite_existing && is_file_complete(output_path) {
            info!("File already exists and is complete: {}", output_path.display());
            return Ok(output_path.to_path_buf());
        }

        // Ensure output directory exists
        if let Some(parent) = output_path.parent() {
            ensure_directory_exists(parent)?;
        }

        // Create headers
        let mut headers = HeaderMap::new();
        if let Some(user_agent) = &options.user_agent {
            headers.insert(reqwest::header::USER_AGENT, HeaderValue::from_str(user_agent).unwrap_or_default());
        }

        if let Some(cookies) = &options.cookies {
            headers.insert(reqwest::header::COOKIE, HeaderValue::from_str(cookies).unwrap_or_default());
        }

        if let Some(custom_headers) = &options.headers {
            for (key, value) in custom_headers {
                if let Ok(header_value) = HeaderValue::from_str(value) {
                    headers.insert(key.parse().unwrap_or_default(), header_value);
                }
            }
        }

        // Get content length
        let content_length = self.get_content_length(url, &headers).await?;

        // Create progress bar
        let progress = ProgressBar::new(content_length.unwrap_or(0));
        progress.set_style(
            ProgressStyle::default_bar()
                .template("[{elapsed_precise}] [{bar:40.cyan/blue}] {bytes}/{total_bytes} ({eta})")?
                .progress_chars("=>-"),
        );

        // Download file
        let file = File::create(output_path).map_err(|e| {
            CrawlerError::IoError(std::io::Error::new(
                std::io::ErrorKind::Other,
                format!("Failed to create output file '{}': {}", output_path.display(), e),
            ))
        })?;

        let file = Arc::new(Mutex::new(file));
        let downloaded = Arc::new(Mutex::new(0u64));
        let start_time = Instant::now();

        // Initialize progress
        if let Some(callback) = &self.progress_callback {
            callback(DownloadProgress {
                total_size: content_length,
                downloaded: 0,
                speed: 0.0,
                eta: None,
                status: DownloadStatus::Initializing,
            });
        }

        // Start download
        let response = self.http_client.get_with_headers(url, Some(headers)).await?;

        if !response.status().is_success() {
            return Err(CrawlerError::DownloadError(format!(
                "Failed to download file: HTTP status {}",
                response.status()
            )));
        }

        let mut stream = response.bytes_stream();

        let mut last_update = Instant::now();
        let mut last_downloaded = 0u64;

        while let Some(chunk_result) = stream.next().await {
            let chunk = chunk_result.map_err(|e| CrawlerError::DownloadError(format!("Failed to download chunk: {}", e)))?;

            let mut file_guard = file.lock().unwrap();
            file_guard.write_all(&chunk).map_err(|e| {
                CrawlerError::IoError(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("Failed to write to output file: {}", e),
                ))
            })?;

            let chunk_size = chunk.len() as u64;
            let mut downloaded_guard = downloaded.lock().unwrap();
            *downloaded_guard += chunk_size;

            // Update progress
            progress.set_position(*downloaded_guard);

            // Calculate download speed and ETA
            let now = Instant::now();
            if now.duration_since(last_update).as_millis() > 1000 {
                let elapsed = now.duration_since(last_update).as_secs_f64();
                let bytes_since_last_update = *downloaded_guard - last_downloaded;
                let speed = bytes_since_last_update as f64 / elapsed;

                let eta = if let Some(total) = content_length {
                    let remaining = total - *downloaded_guard;
                    if speed > 0.0 {
                        Some(Duration::from_secs_f64(remaining as f64 / speed))
                    } else {
                        None
                    }
                } else {
                    None
                };

                // Call progress callback
                if let Some(callback) = &self.progress_callback {
                    callback(DownloadProgress {
                        total_size: content_length,
                        downloaded: *downloaded_guard,
                        speed,
                        eta,
                        status: DownloadStatus::Downloading,
                    });
                }

                last_update = now;
                last_downloaded = *downloaded_guard;
            }
        }

        // Finalize download
        progress.finish_with_message("Download complete");

        // Call progress callback with completed status
        if let Some(callback) = &self.progress_callback {
            callback(DownloadProgress {
                total_size: content_length,
                downloaded: *downloaded.lock().unwrap(),
                speed: 0.0,
                eta: None,
                status: DownloadStatus::Completed,
            });
        }

        Ok(output_path.to_path_buf())
    }

    async fn get_content_length(&self, url: &str, headers: &HeaderMap) -> Result<Option<u64>> {
        let response = self.http_client.get_with_headers(url, Some(headers.clone())).await?;

        if !response.status().is_success() {
            return Err(CrawlerError::DownloadError(format!(
                "Failed to get content length: HTTP status {}",
                response.status()
            )));
        }

        Ok(response.content_length())
    }

    pub async fn download_with_resume(
        &self,
        url: &str,
        output_path: &Path,
        options: &DownloadOptions,
    ) -> Result<PathBuf> {
        // Ensure output directory exists
        if let Some(parent) = output_path.parent() {
            ensure_directory_exists(parent)?;
        }

        // Create headers
        let mut headers = HeaderMap::new();
        if let Some(user_agent) = &options.user_agent {
            headers.insert(reqwest::header::USER_AGENT, HeaderValue::from_str(user_agent).unwrap_or_default());
        }

        if let Some(cookies) = &options.cookies {
            headers.insert(reqwest::header::COOKIE, HeaderValue::from_str(cookies).unwrap_or_default());
        }

        if let Some(custom_headers) = &options.headers {
            for (key, value) in custom_headers {
                if let Ok(header_value) = HeaderValue::from_str(value) {
                    headers.insert(key.parse().unwrap_or_default(), header_value);
                }
            }
        }

        // Get content length
        let content_length = self.get_content_length(url, &headers).await?;

        // Check if file exists and get its size
        let mut downloaded_size = 0u64;
        let file = if output_path.exists() && options.overwrite_existing {
            // If overwrite is enabled, truncate the file
            File::create(output_path)
        } else if output_path.exists() {
            // If file exists, get its size and append to it
            let metadata = std::fs::metadata(output_path).map_err(|e| {
                CrawlerError::IoError(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("Failed to get metadata for file '{}': {}", output_path.display(), e),
                ))
            })?;

            downloaded_size = metadata.len();

            // If file is already complete, return
            if let Some(total_size) = content_length {
                if downloaded_size >= total_size {
                    info!("File already exists and is complete: {}", output_path.display());
                    return Ok(output_path.to_path_buf());
                }
            }

            // Add Range header for resuming download
            headers.insert(RANGE, HeaderValue::from_str(&format!("bytes={}-", downloaded_size)).unwrap_or_default());

            std::fs::OpenOptions::new().append(true).open(output_path)
        } else {
            // If file doesn't exist, create it
            File::create(output_path)
        }
        .map_err(|e| {
            CrawlerError::IoError(std::io::Error::new(
                std::io::ErrorKind::Other,
                format!("Failed to open output file '{}': {}", output_path.display(), e),
            ))
        })?;

        let file = Arc::new(Mutex::new(file));
        let downloaded = Arc::new(Mutex::new(downloaded_size));
        let start_time = Instant::now();

        // Create progress bar
        let progress = ProgressBar::new(content_length.unwrap_or(0));
        progress.set_style(
            ProgressStyle::default_bar()
                .template("[{elapsed_precise}] [{bar:40.cyan/blue}] {bytes}/{total_bytes} ({eta})")?
                .progress_chars("=>-"),
        );
        progress.set_position(downloaded_size);

        // Initialize progress
        if let Some(callback) = &self.progress_callback {
            callback(DownloadProgress {
                total_size: content_length,
                downloaded: downloaded_size,
                speed: 0.0,
                eta: None,
                status: DownloadStatus::Initializing,
            });
        }

        // Start download
        let response = self.http_client.get_with_headers(url, Some(headers)).await?;

        if !response.status().is_success() && !response.status().as_u16() == 206 {
            return Err(CrawlerError::DownloadError(format!(
                "Failed to download file: HTTP status {}",
                response.status()
            )));
        }

        let mut stream = response.bytes_stream();

        let mut last_update = Instant::now();
        let mut last_downloaded = downloaded_size;

        while let Some(chunk_result) = stream.next().await {
            let chunk = chunk_result.map_err(|e| CrawlerError::DownloadError(format!("Failed to download chunk: {}", e)))?;

            let mut file_guard = file.lock().unwrap();
            file_guard.write_all(&chunk).map_err(|e| {
                CrawlerError::IoError(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("Failed to write to output file: {}", e),
                ))
            })?;

            let chunk_size = chunk.len() as u64;
            let mut downloaded_guard = downloaded.lock().unwrap();
            *downloaded_guard += chunk_size;

            // Update progress
            progress.set_position(*downloaded_guard);

            // Calculate download speed and ETA
            let now = Instant::now();
            if now.duration_since(last_update).as_millis() > 1000 {
                let elapsed = now.duration_since(last_update).as_secs_f64();
                let bytes_since_last_update = *downloaded_guard - last_downloaded;
                let speed = bytes_since_last_update as f64 / elapsed;

                let eta = if let Some(total) = content_length {
                    let remaining = total - *downloaded_guard;
                    if speed > 0.0 {
                        Some(Duration::from_secs_f64(remaining as f64 / speed))
                    } else {
                        None
                    }
                } else {
                    None
                };

                // Call progress callback
                if let Some(callback) = &self.progress_callback {
                    callback(DownloadProgress {
                        total_size: content_length,
                        downloaded: *downloaded_guard,
                        speed,
                        eta,
                        status: DownloadStatus::Downloading,
                    });
                }

                last_update = now;
                last_downloaded = *downloaded_guard;
            }
        }

        // Finalize download
        progress.finish_with_message("Download complete");

        // Call progress callback with completed status
        if let Some(callback) = &self.progress_callback {
            callback(DownloadProgress {
                total_size: content_length,
                downloaded: *downloaded.lock().unwrap(),
                speed: 0.0,
                eta: None,
                status: DownloadStatus::Completed,
            });
        }

        Ok(output_path.to_path_buf())
    }
}