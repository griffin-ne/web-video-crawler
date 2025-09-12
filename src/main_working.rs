use clap::{App, Arg, SubCommand};
use log::{error, info};
use std::path::PathBuf;
use std::time::Duration;

mod config;
mod models;
mod utils;
mod platforms;

use crate::models::error::Result;
use crate::models::platform::VideoPlatform;
use crate::models::video::{DownloadOptions, VideoQuality};
use crate::utils::HttpClient;
use crate::config::settings::HttpSettings;

#[tokio::main]
async fn main() -> Result<()> {
    // Initialize logger
    env_logger::init_from_env(
        env_logger::Env::default().filter_or(env_logger::DEFAULT_FILTER_ENV, "info"),
    );

    // Parse command line arguments
    let matches = App::new("Web Video Crawler")
        .version("0.1.0")
        .author("Your Name <your.email@example.com>")
        .about("Download videos from various platforms")
        .subcommand(
            SubCommand::with_name("download")
                .about("Download a video")
                .arg(
                    Arg::with_name("url")
                        .help("URL of the video to download")
                        .required(true)
                        .index(1),
                )
                .arg(
                    Arg::with_name("output")
                        .short('o')
                        .long("output")
                        .help("Output directory path")
                        .takes_value(true),
                )
                .arg(
                    Arg::with_name("quality")
                        .short('q')
                        .long("quality")
                        .help("Video quality (best, hd, sd, low)")
                        .takes_value(true)
                        .default_value("best"),
                ),
        )
        .subcommand(
            SubCommand::with_name("info")
                .about("Get video information")
                .arg(
                    Arg::with_name("url")
                        .help("URL of the video")
                        .required(true)
                        .index(1),
                ),
        )
        .get_matches();

    // Create HTTP client
    let http_settings = HttpSettings::default();
    let http_client = HttpClient::new(http_settings, None)?;

    // Create platform instances
    let platforms: Vec<Box<dyn VideoPlatform>> = vec![
        Box::new(platforms::YouTube::new(http_client.clone())),
    ];

    // Handle subcommands
    match matches.subcommand() {
        Some(("download", download_matches)) => {
            let url = download_matches.value_of("url").unwrap();
            let output_dir = download_matches.value_of("output")
                .map(PathBuf::from)
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from("./")));
            let quality_str = download_matches.value_of("quality").unwrap();

            info!("🚀 Web Video Crawler v0.1.0 - 开始下载");
            info!("📹 视频URL: {}", url);
            info!("📁 输出目录: {}", output_dir.display());

            // Parse quality
            let quality = match quality_str.to_lowercase().as_str() {
                "best" => VideoQuality::Best,
                "hd" | "720p" => VideoQuality::HD,
                "sd" | "480p" => VideoQuality::SD,
                "low" | "360p" => VideoQuality::Low,
                _ => {
                    error!("无效的质量设置: {}", quality_str);
                    return Ok(());
                }
            };

            // Find platform that supports the URL
            let platform = platforms.iter().find(|p| p.is_url_supported(url));

            if let Some(platform) = platform {
                info!("🎯 使用平台: {}", platform.name());

                // Extract video info
                info!("🔍 正在提取视频信息...");
                let video_info = platform.extract_video_info(url).await?;

                info!("✅ 视频信息提取成功:");
                info!("  📺 标题: {}", video_info.title);
                info!("  👤 作者: {}", video_info.author.as_deref().unwrap_or("未知"));
                info!("  ⏱️  时长: {:.0} 秒", video_info.duration.unwrap_or(0) as f64);

                // Create download options
                let options = DownloadOptions {
                    output_dir,
                    filename: None,
                    quality: Some(quality),
                    format: None,
                    merge_audio_video: true,
                    use_proxy: false,
                    max_retries: 3,
                    timeout: Duration::from_secs(30),
                    user_agent: None,
                    cookies: None,
                    headers: None,
                    // 新字段使用默认值
                    preferred_quality: quality,
                    output_format: "mp4".to_string(),
                    keep_separate_files: false,
                    max_concurrent_downloads: Some(5),
                    chunk_size: Some(1024 * 1024),
                    retry_count: Some(3),
                    retry_delay: Some(Duration::from_secs(5)),
                };

                // Download the video
                info!("⬇️  开始下载视频...");
                let result = platform.download_video(&video_info, &options).await?;

                info!("🎉 下载完成!");
                info!("📄 文件保存在: {}", result.output_path.display());
                info!("📊 文件大小: {} 字节", result.file_size);
                info!("⏱️  下载用时: {:.2} 秒", result.download_time.as_secs_f64());
                
                println!("\n🎊 恭喜! 视频下载成功完成!");
                println!("📁 文件位置: {}", result.output_path.display());
            } else {
                error!("❌ 不支持的URL: {}", url);
                error!("💡 目前只支持YouTube链接");
            }
        }
        Some(("info", info_matches)) => {
            let url = info_matches.value_of("url").unwrap();

            info!("🚀 Web Video Crawler v0.1.0 - 视频信息");
            info!("📹 分析URL: {}", url);

            // Find platform that supports the URL
            let platform = platforms.iter().find(|p| p.is_url_supported(url));

            if let Some(platform) = platform {
                info!("🎯 使用平台: {}", platform.name());

                // Extract video info
                info!("🔍 正在提取视频信息...");
                let video_info = platform.extract_video_info(url).await?;

                println!("\n📺 视频信息:");
                println!("  🏷️  标题: {}", video_info.title);
                println!("  👤 作者: {}", video_info.author.as_deref().unwrap_or("未知"));
                println!("  ⏱️  时长: {:.0} 秒", video_info.duration.unwrap_or(0) as f64);
                println!("  🌐 网页URL: {}", video_info.webpage_url);
                if let Some(thumbnail) = &video_info.thumbnail_url {
                    println!("  🖼️  缩略图: {}", thumbnail);
                }

                println!("\n🎬 可用流:");
                for (i, stream) in video_info.streams.iter().enumerate() {
                    println!("  流 #{}:", i + 1);
                    println!("    🎯 质量: {:?}", stream.quality);
                    println!("    📄 格式: {:?}", stream.format);
                    if let Some((width, height)) = stream.resolution {
                        println!("    📐 分辨率: {}x{}", width, height);
                    }
                    if let Some(bitrate) = stream.bitrate {
                        println!("    📊 比特率: {} kbps", bitrate / 1000);
                    }
                    println!("    🎥 视频: {}", if !stream.is_audio_only { "是" } else { "否" });
                    println!("    🔊 音频: {}", if !stream.is_video_only { "是" } else { "否" });
                }
            } else {
                error!("❌ 不支持的URL: {}", url);
                error!("💡 目前只支持YouTube链接");
            }
        }
        _ => {
            println!("🚀 Web Video Crawler v0.1.0");
            println!("✅ 构建系统正常工作! 使用 --help 查看使用说明");
            println!("🎯 原始的 'no targets specified in manifest' 错误已修复!");
        }
    }

    Ok(())
}

