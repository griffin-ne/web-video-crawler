use log::{debug, error, info};
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use tempfile::tempdir;

use crate::models::error::{CrawlerError, Result};
use crate::models::video::{PlatformType, VideoInfo};

/// Creates a directory if it doesn't exist
pub fn ensure_directory_exists<P: AsRef<Path>>(path: P) -> Result<()> {
    let path = path.as_ref();
    if !path.exists() {
        fs::create_dir_all(path).map_err(|e| {
            CrawlerError::IoError(io::Error::new(
                io::ErrorKind::Other,
                format!("Failed to create directory '{}': {}", path.display(), e),
            ))
        })?;
        debug!("Created directory: {}", path.display());
    }
    Ok(())
}

/// Generates a file path for the downloaded video
pub fn generate_output_path(
    video_info: &VideoInfo,
    output_dir: &Path,
    filename_template: &str,
    extension: &str,
    organize_by_platform: bool,
) -> Result<PathBuf> {
    let mut dir = output_dir.to_path_buf();

    // Organize by platform if enabled
    if organize_by_platform {
        let platform_dir = match video_info.platform {
            PlatformType::YouTube => "youtube",
            PlatformType::Bilibili => "bilibili",
            PlatformType::Douyin => "douyin",
            PlatformType::Tencent => "tencent",
            PlatformType::IQiyi => "iqiyi",
            PlatformType::Youku => "youku",
        };
        dir = dir.join(platform_dir);
        ensure_directory_exists(&dir)?;
    }

    // Generate filename from template
    let filename = filename_template
        .replace("{title}", &sanitize_filename(&video_info.title))
        .replace("{id}", &video_info.id)
        .replace("{ext}", extension)
        .replace("{author}", &video_info.author.clone().unwrap_or_default());

    Ok(dir.join(filename))
}

/// Sanitizes a filename by removing invalid characters
pub fn sanitize_filename(filename: &str) -> String {
    let invalid_chars = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
    let mut sanitized = filename.to_string();
    for c in invalid_chars.iter() {
        sanitized = sanitized.replace(*c, "_");
    }
    sanitized
}

/// Creates a temporary directory for storing downloaded segments
pub fn create_temp_directory() -> Result<tempfile::TempDir> {
    tempdir().map_err(|e| {
        CrawlerError::IoError(io::Error::new(
            io::ErrorKind::Other,
            format!("Failed to create temporary directory: {}", e),
        ))
    })
}

/// Writes data to a file
pub fn write_to_file<P: AsRef<Path>>(path: P, data: &[u8]) -> Result<()> {
    let path = path.as_ref();
    let parent = path.parent().ok_or_else(|| {
        CrawlerError::IoError(io::Error::new(
            io::ErrorKind::Other,
            format!("Invalid path: {}", path.display()),
        ))
    })?;

    ensure_directory_exists(parent)?;

    let file = File::create(path).map_err(|e| {
        CrawlerError::IoError(io::Error::new(
            io::ErrorKind::Other,
            format!("Failed to create file '{}': {}", path.display(), e),
        ))
    })?;

    let mut writer = BufWriter::new(file);
    writer.write_all(data).map_err(|e| {
        CrawlerError::IoError(io::Error::new(
            io::ErrorKind::Other,
            format!("Failed to write to file '{}': {}", path.display(), e),
        ))
    })?;

    writer.flush().map_err(|e| {
        CrawlerError::IoError(io::Error::new(
            io::ErrorKind::Other,
            format!("Failed to flush file '{}': {}", path.display(), e),
        ))
    })?;

    Ok(())
}

/// Reads data from a file
pub fn read_from_file<P: AsRef<Path>>(path: P) -> Result<Vec<u8>> {
    let path = path.as_ref();
    let mut file = File::open(path).map_err(|e| {
        CrawlerError::IoError(io::Error::new(
            io::ErrorKind::Other,
            format!("Failed to open file '{}': {}", path.display(), e),
        ))
    })?;

    let mut data = Vec::new();
    file.read_to_end(&mut data).map_err(|e| {
        CrawlerError::IoError(io::Error::new(
            io::ErrorKind::Other,
            format!("Failed to read from file '{}': {}", path.display(), e),
        ))
    })?;

    Ok(data)
}

/// Checks if a file exists and has a non-zero size
pub fn is_file_complete<P: AsRef<Path>>(path: P) -> bool {
    let path = path.as_ref();
    if !path.exists() {
        return false;
    }

    match fs::metadata(path) {
        Ok(metadata) => metadata.is_file() && metadata.len() > 0,
        Err(_) => false,
    }
}

/// Gets the file size
pub fn get_file_size<P: AsRef<Path>>(path: P) -> Result<u64> {
    let path = path.as_ref();
    let metadata = fs::metadata(path).map_err(|e| {
        CrawlerError::IoError(io::Error::new(
            io::ErrorKind::Other,
            format!("Failed to get metadata for file '{}': {}", path.display(), e),
        ))
    })?;

    Ok(metadata.len())
}

/// Appends data to a file
pub fn append_to_file<P: AsRef<Path>>(path: P, data: &[u8]) -> Result<()> {
    let path = path.as_ref();
    let file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| {
            CrawlerError::IoError(io::Error::new(
                io::ErrorKind::Other,
                format!("Failed to open file for appending '{}': {}", path.display(), e),
            ))
        })?;

    let mut writer = BufWriter::new(file);
    writer.write_all(data).map_err(|e| {
        CrawlerError::IoError(io::Error::new(
            io::ErrorKind::Other,
            format!("Failed to append to file '{}': {}", path.display(), e),
        ))
    })?;

    writer.flush().map_err(|e| {
        CrawlerError::IoError(io::Error::new(
            io::ErrorKind::Other,
            format!("Failed to flush file '{}': {}", path.display(), e),
        ))
    })?;

    Ok(())
}