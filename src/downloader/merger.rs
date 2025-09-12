use log::{debug, error, info, warn};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::config::settings::FfmpegSettings;
use crate::models::error::{CrawlerError, Result};
use crate::models::video::{DownloadProgress, DownloadStatus, VideoFormat};
use crate::utils::file_utils::ensure_directory_exists;

pub struct VideoMerger {
    ffmpeg_settings: FfmpegSettings,
    progress_callback: Option<Box<dyn Fn(DownloadProgress) + Send + Sync>>,
}

impl VideoMerger {
    pub fn new(ffmpeg_settings: FfmpegSettings) -> Self {
        Self {
            ffmpeg_settings,
            progress_callback: None,
        }
    }

    pub fn set_progress_callback<F>(&mut self, callback: F)
    where
        F: Fn(DownloadProgress) + Send + Sync + 'static,
    {
        self.progress_callback = Some(Box::new(callback));
    }

    /// Merge video segments into a single file
    pub fn merge_segments(
        &self,
        segment_files: &[PathBuf],
        output_path: &Path,
        format: VideoFormat,
    ) -> Result<PathBuf> {
        if segment_files.is_empty() {
            return Err(CrawlerError::MergeError(
                "No segment files provided for merging".to_string(),
            ));
        }

        // Ensure output directory exists
        if let Some(parent) = output_path.parent() {
            ensure_directory_exists(parent)?;
        }

        // Check if we have FFmpeg available
        if self.is_ffmpeg_available() {
            info!("Using FFmpeg to merge {} segments", segment_files.len());
            self.merge_with_ffmpeg(segment_files, output_path, format)
        } else {
            info!("FFmpeg not available, using binary concatenation");
            self.merge_binary(segment_files, output_path)
        }
    }

    /// Merge video and audio streams
    pub fn merge_streams(
        &self,
        video_path: &Path,
        audio_path: &Path,
        output_path: &Path,
        format: VideoFormat,
    ) -> Result<PathBuf> {
        // Check if we have FFmpeg available
        if !self.is_ffmpeg_available() {
            return Err(CrawlerError::MergeError(
                "FFmpeg is required to merge video and audio streams".to_string(),
            ));
        }

        // Ensure output directory exists
        if let Some(parent) = output_path.parent() {
            ensure_directory_exists(parent)?;
        }

        info!(
            "Merging video and audio streams: {} + {} -> {}",
            video_path.display(),
            audio_path.display(),
            output_path.display()
        );

        // Call progress callback with initializing status
        if let Some(callback) = &self.progress_callback {
            callback(DownloadProgress {
                total_size: None,
                downloaded: 0,
                speed: 0.0,
                eta: None,
                status: DownloadStatus::Merging,
            });
        }

        let start_time = Instant::now();

        // Build FFmpeg command
        let ffmpeg_path = self.ffmpeg_settings.ffmpeg_path.as_ref()
            .map(|p| p.as_os_str())
            .unwrap_or_else(|| std::ffi::OsStr::new("ffmpeg"));
        let mut cmd = Command::new(ffmpeg_path);
        cmd.arg("-i")
            .arg(video_path)
            .arg("-i")
            .arg(audio_path)
            .arg("-c:v")
            .arg("copy"); // Copy video stream without re-encoding

        // Set audio codec based on format
        match format {
            VideoFormat::MP4 => {
                cmd.arg("-c:a").arg("aac"); // Use AAC for MP4
            }
            VideoFormat::WebM => {
                cmd.arg("-c:a").arg("libopus"); // Use Opus for WebM
            }
            VideoFormat::MKV => {
                cmd.arg("-c:a").arg("copy"); // Copy audio for MKV
            }
            _ => {
                cmd.arg("-c:a").arg("copy"); // Default: copy audio
            }
        }

        // Add more FFmpeg options
        cmd.arg("-shortest") // Finish encoding when the shortest input stream ends
            .arg("-map")
            .arg("0:v:0") // Map first video stream from first input
            .arg("-map")
            .arg("1:a:0") // Map first audio stream from second input
            .arg("-y") // Overwrite output file if it exists
            .arg(output_path);

        debug!("FFmpeg command: {:?}", cmd);

        // Execute FFmpeg command
        let output = cmd.output().map_err(|e| {
            CrawlerError::FfmpegError(format!("Failed to execute FFmpeg: {}", e))
        })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(CrawlerError::FfmpegError(format!(
                "FFmpeg failed: {}",
                stderr
            )));
        }

        let elapsed = start_time.elapsed();
        info!(
            "Merged streams in {:.2} seconds",
            elapsed.as_secs_f64()
        );

        // Call progress callback with completed status
        if let Some(callback) = &self.progress_callback {
            callback(DownloadProgress {
                total_size: None,
                downloaded: 100, // Just use 100 to indicate completion
                speed: 0.0,
                eta: None,
                status: DownloadStatus::Completed,
            });
        }

        Ok(output_path.to_path_buf())
    }

    /// Check if FFmpeg is available
    fn is_ffmpeg_available(&self) -> bool {
        let ffmpeg_path = &self.ffmpeg_settings.ffmpeg_path;
        let ffmpeg_path = ffmpeg_path.as_ref()
            .map(|p| p.as_os_str())
            .unwrap_or_else(|| std::ffi::OsStr::new("ffmpeg"));
        let result = Command::new(ffmpeg_path).arg("-version").output();

        match result {
            Ok(output) => output.status.success(),
            Err(_) => false,
        }
    }

    /// Merge segments using FFmpeg
    fn merge_with_ffmpeg(
        &self,
        segment_files: &[PathBuf],
        output_path: &Path,
        format: VideoFormat,
    ) -> Result<PathBuf> {
        // Create a temporary file with a list of segments
        let temp_list_path = output_path.with_extension("segments.txt");
        let mut list_file = File::create(&temp_list_path).map_err(|e| {
            CrawlerError::IoError(std::io::Error::new(
                std::io::ErrorKind::Other,
                format!("Failed to create segment list file: {}", e),
            ))
        })?;

        // Write segment file paths to the list file
        for segment in segment_files {
            writeln!(list_file, "file '{}'", segment.display()).map_err(|e| {
                CrawlerError::IoError(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("Failed to write to segment list file: {}", e),
                ))
            })?;
        }

        // Call progress callback with initializing status
        if let Some(callback) = &self.progress_callback {
            callback(DownloadProgress {
                total_size: None,
                downloaded: 0,
                speed: 0.0,
                eta: None,
                status: DownloadStatus::Merging,
            });
        }

        let start_time = Instant::now();

        // Build FFmpeg command
        let ffmpeg_path = self.ffmpeg_settings.ffmpeg_path.as_ref()
            .map(|p| p.as_os_str())
            .unwrap_or_else(|| std::ffi::OsStr::new("ffmpeg"));
        let mut cmd = Command::new(ffmpeg_path);
        cmd.arg("-f")
            .arg("concat")
            .arg("-safe")
            .arg("0")
            .arg("-i")
            .arg(&temp_list_path)
            .arg("-c")
            .arg("copy") // Copy streams without re-encoding
            .arg("-y") // Overwrite output file if it exists
            .arg(output_path);

        debug!("FFmpeg command: {:?}", cmd);

        // Execute FFmpeg command
        let output = cmd.output().map_err(|e| {
            CrawlerError::FfmpegError(format!("Failed to execute FFmpeg: {}", e))
        })?;

        // Clean up the temporary list file
        if let Err(e) = fs::remove_file(&temp_list_path) {
            warn!("Failed to remove temporary segment list file: {}", e);
        }

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(CrawlerError::FfmpegError(format!(
                "FFmpeg failed: {}",
                stderr
            )));
        }

        let elapsed = start_time.elapsed();
        info!(
            "Merged {} segments in {:.2} seconds",
            segment_files.len(),
            elapsed.as_secs_f64()
        );

        // Call progress callback with completed status
        if let Some(callback) = &self.progress_callback {
            callback(DownloadProgress {
                total_size: None,
                downloaded: 100, // Just use 100 to indicate completion
                speed: 0.0,
                eta: None,
                status: DownloadStatus::Completed,
            });
        }

        Ok(output_path.to_path_buf())
    }

    /// Merge segments by binary concatenation (for identical codecs only)
    fn merge_binary(&self, segment_files: &[PathBuf], output_path: &Path) -> Result<PathBuf> {
        info!(
            "Binary merging {} segments to {}",
            segment_files.len(),
            output_path.display()
        );

        // Create output file
        let mut output_file = File::create(output_path).map_err(|e| {
            CrawlerError::IoError(std::io::Error::new(
                std::io::ErrorKind::Other,
                format!("Failed to create output file: {}", e),
            ))
        })?;

        let total_segments = segment_files.len();
        let progress = Arc::new(Mutex::new(0));
        let start_time = Instant::now();

        // Call progress callback with initializing status
        if let Some(callback) = &self.progress_callback {
            callback(DownloadProgress {
                total_size: Some(total_segments as u64),
                downloaded: 0,
                speed: 0.0,
                eta: None,
                status: DownloadStatus::Merging,
            });
        }

        // Process each segment
        for (i, segment_path) in segment_files.iter().enumerate() {
            // Open segment file
            let mut segment_file = File::open(segment_path).map_err(|e| {
                CrawlerError::IoError(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("Failed to open segment file: {}", e),
                ))
            })?;

            // Read segment data
            let mut buffer = Vec::new();
            segment_file.read_to_end(&mut buffer).map_err(|e| {
                CrawlerError::IoError(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("Failed to read segment file: {}", e),
                ))
            })?;

            // Write segment data to output file
            output_file.write_all(&buffer).map_err(|e| {
                CrawlerError::IoError(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("Failed to write to output file: {}", e),
                ))
            })?;

            // Update progress
            let mut progress_count = progress.lock().unwrap();
            *progress_count = i + 1;

            if let Some(callback) = &self.progress_callback {
                let elapsed = start_time.elapsed().as_secs_f64();
                let speed = if elapsed > 0.0 {
                    *progress_count as f64 / elapsed
                } else {
                    0.0
                };

                let remaining = total_segments - *progress_count;
                let eta = if speed > 0.0 {
                    Some(Duration::from_secs_f64(remaining as f64 / speed))
                } else {
                    None
                };

                callback(DownloadProgress {
                    total_size: Some(total_segments as u64),
                    downloaded: *progress_count as u64,
                    speed,
                    eta,
                    status: DownloadStatus::Merging,
                });
            }
        }

        let elapsed = start_time.elapsed();
        info!(
            "Binary merged {} segments in {:.2} seconds",
            segment_files.len(),
            elapsed.as_secs_f64()
        );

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

        Ok(output_path.to_path_buf())
    }
}