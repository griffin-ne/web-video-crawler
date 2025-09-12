use clap::{App, Arg, SubCommand};
use log::{debug, error, info, warn};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod config;
mod downloader;
mod models;
mod platforms;
mod utils;

use crate::models::error::Result;
use crate::models::video::{DownloadOptions, DownloadProgress, VideoQuality};
use crate::platforms::*;
use crate::utils::http_utils::HttpClient;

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
                        .help("Output file path")
                        .takes_value(true),
                )
                .arg(
                    Arg::with_name("quality")
                        .short('q')
                        .long("quality")
                        .help("Video quality (best, ultrahd, fullhd, hd, sd, low, lowest)")
                        .takes_value(true)
                        .default_value("best"),
                )
                .arg(
                    Arg::with_name("format")
                        .short('f')
                        .long("format")
                        .help("Output format (mp4, mkv, webm)")
                        .takes_value(true)
                        .default_value("mp4"),
                )
                .arg(
                    Arg::with_name("no-merge")
                        .long("no-merge")
                        .help("Do not merge video and audio streams")
                        .takes_value(false),
                )
                .arg(
                    Arg::with_name("keep-files")
                        .long("keep-files")
                        .help("Keep temporary files after merging")
                        .takes_value(false),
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
    let http_settings = crate::config::settings::HttpSettings::default();
    let http_client = HttpClient::new(http_settings, None)?;

    // Create platform instances
    let platforms: Vec<Box<dyn models::platform::VideoPlatform>> = vec![
        Box::new(platforms::YouTube::new(http_client.clone())),
    ];

    // Handle subcommands
    match matches.subcommand() {
        Some(("download", download_matches)) => {
            let url = download_matches.value_of("url").unwrap();
            let output = download_matches.value_of("output").map(PathBuf::from);
            let quality_str = download_matches.value_of("quality").unwrap();
            let format = download_matches.value_of("format").unwrap();
            let no_merge = download_matches.is_present("no-merge");
            let keep_files = download_matches.is_present("keep-files");

            // Parse quality
            let quality = match quality_str.to_lowercase().as_str() {
                "best" => VideoQuality::Best,
                "ultrahd" | "4k" => VideoQuality::UltraHD,
                "fullhd" | "1080p" => VideoQuality::FullHD,
                "hd" | "720p" => VideoQuality::HD,
                "sd" | "480p" => VideoQuality::SD,
                "low" | "360p" => VideoQuality::Low,
                "lowest" => VideoQuality::Lowest,
                _ => {
                    error!("Invalid quality: {}", quality_str);
                    return Ok(());
                }
            };

            // Find platform that supports the URL
            let platform = platforms.iter().find(|p| p.is_url_supported(url));

            if let Some(platform) = platform {
                info!("Using platform: {}", platform.name());

                // Extract video info
                info!("Extracting video information...");
                let video_info = platform.extract_video_info(url).await?;

                info!("Video title: {}", video_info.title);
                info!("Video author: {}", video_info.author.as_deref().unwrap_or("Unknown"));
                info!("Video duration: {:.2} seconds", video_info.duration.unwrap_or(0) as f64);

                // Determine output path
                let output_path = if let Some(path) = output {
                    path
                } else {
                    // Create a safe filename from the title
                    let safe_title = video_info.title.replace(|c: char| !c.is_alphanumeric() && c != ' ', "_");
                    let safe_title = safe_title.trim().replace(" ", "_");
                    PathBuf::from(format!("{}.{}", safe_title, format))
                };

                // Create download options
                let options = DownloadOptions {
                    preferred_quality: quality,
                    output_format: format.to_string(),
                    merge_audio_video: !no_merge,
                    keep_separate_files: keep_files,
                    max_concurrent_downloads: Some(5),
                    chunk_size: Some(1024 * 1024), // 1MB chunks
                    timeout: Duration::from_secs(30),
                    retry_count: Some(3),
                    retry_delay: Some(Duration::from_secs(5)),
                    // Fill in the required fields with defaults
                    output_dir: std::env::current_dir().unwrap_or_else(|_| PathBuf::from("./")),
                    filename: None,
                    quality: Some(quality),
                    format: None,
                    use_proxy: false,
                    max_retries: 3,
                    user_agent: None,
                    cookies: None,
                    headers: None,
                };

                // Setup progress callback
                let start_time = Instant::now();
                let progress_callback = Box::new(move |progress: DownloadProgress| {
                    let elapsed = start_time.elapsed().as_secs_f64();
                    let speed = if elapsed > 0.0 {
                        progress.downloaded as f64 / elapsed / 1024.0 / 1024.0
                    } else {
                        0.0
                    };

                    match progress.status {
                        models::video::DownloadStatus::Downloading => {
                            if let Some(total) = progress.total_size {
                                let percent = (progress.downloaded as f64 / total as f64 * 100.0) as u32;
                                print!(
                                    "\rDownloading: {}% ({}/{} MB) at {:.2} MB/s",
                                    percent,
                                    progress.downloaded / 1024 / 1024,
                                    total / 1024 / 1024,
                                    speed
                                );
                            } else {
                                print!(
                                    "\rDownloading: {} MB at {:.2} MB/s",
                                    progress.downloaded / 1024 / 1024,
                                    speed
                                );
                            }
                        }
                        models::video::DownloadStatus::Merging => {
                            if let Some(percent) = progress.percent {
                                print!("\rMerging: {}%", percent);
                            } else {
                                print!("\rMerging...");
                            }
                        }
                        models::video::DownloadStatus::Completed => {
                            println!(
                                "\rDownload completed: {} MB in {:.2} seconds at {:.2} MB/s",
                                progress.downloaded / 1024 / 1024,
                                elapsed,
                                speed
                            );
                        }
                        models::video::DownloadStatus::Failed(_) => {
                            println!("\rDownload failed: {}", progress.message.as_deref().unwrap_or("Unknown error"));
                        }
                        models::video::DownloadStatus::Initializing => {
                            println!("\rInitializing download...");
                        }
                    }
                });

                // Download the video
                info!("Downloading video to: {}", output_path.display());
                let result = platform
                    .download_video(&video_info, &options)
                    .await?;

                info!("Video downloaded to: {}", result.output_path.display());
            } else {
                error!("No platform supports the URL: {}", url);
            }
        }
        Some(("info", info_matches)) => {
            let url = info_matches.value_of("url").unwrap();

            // Find platform that supports the URL
            let platform = platforms.iter().find(|p| p.is_url_supported(url));

            if let Some(platform) = platform {
                info!("Using platform: {}", platform.name());

                // Extract video info
                info!("Extracting video information...");
                let video_info = platform.extract_video_info(url).await?;

                println!("Video Information:");
                println!("  Title: {}", video_info.title);
                println!("  Author: {}", video_info.author.as_deref().unwrap_or("Unknown"));
                println!("  Duration: {:.2} seconds", video_info.duration.unwrap_or(0) as f64);
                println!("  Webpage URL: {}", video_info.webpage_url);
                if let Some(thumbnail) = &video_info.thumbnail_url {
                    println!("  Thumbnail URL: {}", thumbnail);
                }

                println!("\nAvailable Streams:");
                for (i, stream) in video_info.streams.iter().enumerate() {
                    println!("  Stream #{}:", i + 1);
                    println!("    Quality: {:?}", stream.quality);
                    println!("    Format: {:?}", stream.format);
                    if let Some((width, height)) = stream.resolution {
                        println!("    Resolution: {}x{}", width, height);
                    }
                    if let Some(bitrate) = stream.bitrate {
                        println!("    Bitrate: {} kbps", bitrate / 1000);
                    }
                    if let Some(codec) = &stream.codec {
                        println!("    Codec: {}", codec);
                    }
                    println!("    Video: {}", if !stream.is_audio_only { "Yes" } else { "No" });
                    println!("    Audio: {}", if !stream.is_video_only { "Yes" } else { "No" });
                }
            } else {
                error!("No platform supports the URL: {}", url);
            }
        }
        _ => {
            println!("Use --help for usage information");
        }
    }

    Ok(())
}
