use async_trait::async_trait;
use serde_json::Value;
use std::process::Command;
use std::path::{Path, PathBuf};
use tokio::process::Command as TokioCommand;

use crate::models::{
    error::{CrawlerError, Result},
    platform::VideoPlatform,
    video::{VideoInfo, VideoStream, VideoQuality, VideoFormat, PlatformType, DownloadOptions, DownloadResult},
};
use crate::utils::HttpClient;

pub struct YouTube {
    http_client: HttpClient,
}

impl YouTube {
    pub fn new(http_client: HttpClient) -> Self {
        Self { http_client }
    }

    /// 使用yt-dlp获取视频信息
    async fn get_video_info_with_ytdlp(&self, url: &str) -> Result<Value> {
        let output = TokioCommand::new("yt-dlp")
            .args(&[
                "--dump-json",
                "--no-download",
                "--no-warnings",
                url
            ])
            .output()
            .await
            .map_err(|e| CrawlerError::ExtractionError(format!("执行yt-dlp失败: {}", e)))?;

        if !output.status.success() {
            let error_msg = String::from_utf8_lossy(&output.stderr);
            return Err(CrawlerError::ExtractionError(format!("yt-dlp错误: {}", error_msg)));
        }

        let json_str = String::from_utf8_lossy(&output.stdout);
        let json_value: Value = serde_json::from_str(&json_str)
            .map_err(|e| CrawlerError::JsonParseError(e))?;

        Ok(json_value)
    }

    /// 解析质量字符串到VideoQuality枚举
    fn parse_quality(&self, height: Option<u64>, format_note: Option<&str>) -> VideoQuality {
        if let Some(h) = height {
            match h {
                h if h >= 2160 => VideoQuality::Best,  // 4K+
                h if h >= 1080 => VideoQuality::FullHD, // 1080p
                h if h >= 720 => VideoQuality::HD,     // 720p
                h if h >= 480 => VideoQuality::SD,     // 480p
                _ => VideoQuality::Low,                 // 360p or lower
            }
        } else if let Some(note) = format_note {
            match note.to_lowercase().as_str() {
                s if s.contains("1080") => VideoQuality::FullHD,
                s if s.contains("720") => VideoQuality::HD,
                s if s.contains("480") => VideoQuality::SD,
                s if s.contains("360") => VideoQuality::Low,
                _ => VideoQuality::SD,
            }
        } else {
            VideoQuality::SD
        }
    }

    /// 解析格式字符串到VideoFormat枚举
    fn parse_format(&self, ext: Option<&str>) -> VideoFormat {
        match ext {
            Some("mp4") => VideoFormat::MP4,
            Some("webm") => VideoFormat::WebM,
            Some("mkv") => VideoFormat::MKV,
            Some("m4a") => VideoFormat::MP4, // 音频格式
            _ => VideoFormat::MP4,
        }
    }
}

#[async_trait]
impl VideoPlatform for YouTube {
    fn name(&self) -> &'static str {
        "YouTube"
    }

    fn is_url_supported(&self, url: &str) -> bool {
        url.contains("youtube.com") || url.contains("youtu.be")
    }

    async fn extract_video_info(&self, url: &str) -> Result<VideoInfo> {
        println!("🔍 正在使用yt-dlp分析YouTube视频...");
        
        let json_data = self.get_video_info_with_ytdlp(url).await?;
        
        // 提取基本信息
        let id = json_data["id"].as_str().unwrap_or("unknown").to_string();
        let title = json_data["title"].as_str().unwrap_or("Unknown Title").to_string();
        let description = json_data["description"].as_str().map(|s| s.to_string());
        let author = json_data["uploader"].as_str().map(|s| s.to_string());
        let duration = json_data["duration"].as_u64();
        let thumbnail_url = json_data["thumbnail"].as_str().map(|s| s.to_string());
        let upload_date = json_data["upload_date"].as_str().map(|s| s.to_string());
        let view_count = json_data["view_count"].as_u64();
        let like_count = json_data["like_count"].as_u64();

        // 解析可用格式
        let mut streams = Vec::new();
        if let Some(formats) = json_data["formats"].as_array() {
            for format in formats {
                let url = format["url"].as_str().unwrap_or("").to_string();
                if url.is_empty() {
                    continue;
                }

                let ext = format["ext"].as_str();
                let height = format["height"].as_u64();
                let width = format["width"].as_u64();
                let format_note = format["format_note"].as_str();
                let acodec = format["acodec"].as_str();
                let vcodec = format["vcodec"].as_str();
                let filesize = format["filesize"].as_u64();
                let tbr = format["tbr"].as_f64().map(|f| f as u32);

                let quality = self.parse_quality(height, format_note);
                let format_enum = self.parse_format(ext);

                // 判断是否为纯音频或纯视频
                let is_audio_only = vcodec.map_or(false, |v| v == "none");
                let is_video_only = acodec.map_or(false, |a| a == "none");

                let stream = VideoStream {
                    url,
                    quality,
                    format: format_enum,
                    is_audio_only,
                    is_video_only,
                    resolution: if let (Some(w), Some(h)) = (width, height) {
                        Some((w as u32, h as u32))
                    } else {
                        None
                    },
                    bitrate: tbr,
                    size: filesize,
                    width: width.map(|w| w as u32),
                    height: height.map(|h| h as u32),
                    codec: vcodec.or(acodec).map(|s| s.to_string()),
                    is_video: !is_audio_only,
                    is_audio: !is_video_only,
                };

                streams.push(stream);
            }
        }

        // 按质量排序，最好的在前面
        streams.sort_by(|a, b| {
            let a_score = match a.quality {
                VideoQuality::Best => 5,
                VideoQuality::FullHD => 4,
                VideoQuality::HD => 3,
                VideoQuality::SD => 2,
                VideoQuality::Low => 1,
                _ => 0,
            };
            let b_score = match b.quality {
                VideoQuality::Best => 5,
                VideoQuality::FullHD => 4,
                VideoQuality::HD => 3,
                VideoQuality::SD => 2,
                VideoQuality::Low => 1,
                _ => 0,
            };
            b_score.cmp(&a_score)
        });

        let video_info = VideoInfo {
            id,
            title,
            description,
            author,
            duration,
            thumbnail_url,
            platform: PlatformType::YouTube,
            url: url.to_string(),
            webpage_url: url.to_string(),
            streams,
            upload_date,
            view_count,
            like_count,
        };

        Ok(video_info)
    }

    async fn download_video(&self, video_info: &VideoInfo, options: &DownloadOptions) -> Result<DownloadResult> {
        println!("🚀 开始下载视频: {}", video_info.title);
        println!("📁 输出目录: {}", options.output_dir.display());
        
        // 确保输出目录存在
        std::fs::create_dir_all(&options.output_dir)
            .map_err(|e| CrawlerError::IoError(e))?;

        // 选择最佳格式
        let preferred_quality = options.preferred_quality;
        let is_audio_only = matches!(preferred_quality, VideoQuality::Low) && 
            video_info.streams.iter().any(|s| s.is_audio_only);

        // 构建yt-dlp命令
        let mut cmd = TokioCommand::new("yt-dlp");
        
        // 基本参数
        cmd.args(&[
            "--no-warnings",
            "--progress",
            "--output", &format!("{}/%(title)s.%(ext)s", options.output_dir.display()),
        ]);

        // 根据需求选择格式
        if is_audio_only {
            // 下载音频
            cmd.args(&[
                "--extract-audio",
                "--audio-format", "mp3",
                "--audio-quality", "0", // 最佳质量
            ]);
            println!("🎵 下载模式: 仅音频 (MP3)");
        } else {
            // 下载视频
            let format_selector = match preferred_quality {
                VideoQuality::Best => "best[height<=2160]",
                VideoQuality::FullHD => "best[height<=1080]",
                VideoQuality::HD => "best[height<=720]",
                VideoQuality::SD => "best[height<=480]",
                VideoQuality::Low => "worst",
                _ => "best",
            };
            cmd.args(&[
                "--format", format_selector,
                "--merge-output-format", "mp4",
            ]);
            println!("🎬 下载模式: 视频 ({})", format!("{:?}", preferred_quality));
        }

        // 添加URL
        cmd.arg(&video_info.url);

        println!("⏳ 正在下载，请稍候...");
        let start_time = std::time::Instant::now();

        // 执行下载命令
        let output = cmd.output().await
            .map_err(|e| CrawlerError::DownloadError(format!("执行yt-dlp下载失败: {}", e)))?;

        let download_time = start_time.elapsed();

        if !output.status.success() {
            let error_msg = String::from_utf8_lossy(&output.stderr);
            return Err(CrawlerError::DownloadError(format!("下载失败: {}", error_msg)));
        }

        // 查找下载的文件
        let output_files: Vec<PathBuf> = std::fs::read_dir(&options.output_dir)
            .map_err(|e| CrawlerError::IoError(e))?
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file() && 
                path.file_name()
                    .and_then(|name| name.to_str())
                    .map_or(false, |name| {
                        name.contains(&video_info.title.chars().take(20).collect::<String>()) ||
                        name.ends_with(".mp4") || name.ends_with(".mp3") || 
                        name.ends_with(".webm") || name.ends_with(".mkv")
                    })
            })
            .collect();

        // 找到最新的文件作为下载结果
        let output_path = output_files.into_iter()
            .max_by_key(|path| {
                std::fs::metadata(path)
                    .and_then(|meta| meta.modified())
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
            })
            .ok_or_else(|| CrawlerError::DownloadError("找不到下载的文件".to_string()))?;

        let file_size = std::fs::metadata(&output_path)
            .map_err(|e| CrawlerError::IoError(e))?
            .len();

        println!("✅ 下载完成！文件保存在: {}", output_path.display());
        
        Ok(DownloadResult {
            video_info: video_info.clone(),
            output_path,
            download_time,
            file_size,
        })
    }
}
