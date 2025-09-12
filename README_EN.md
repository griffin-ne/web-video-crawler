[中文](README.md)| *English*
# Web Video Crawler

Web Video Crawler is a versatile video downloading tool written in Rust that supports downloading videos from multiple popular video platforms to your local machine. The tool can automatically handle segmented videos and merge them into complete video files, while featuring anti-anti-scraping mechanisms to bypass most website protections.

## Supported Platforms

- YouTube
- Bilibili
- Douyin (TikTok in China)
- Tencent Video
- iQiyi
- Youku

## Features

- **Multi-platform support**: Download videos from multiple major video platforms
- **Automatic merging**: Automatically detect and merge segmented videos (such as M3U8, DASH formats)
- **Anti-anti-scraping**: Built-in anti-anti-scraping mechanisms to improve download success rate
- **High-quality downloads**: Support for multiple video quality options
- **Progress display**: Real-time display of download progress and speed
- **Concurrent downloads**: Support for multi-threaded concurrent downloads to improve speed
- **Format conversion**: Support for multiple video format outputs (MP4, MKV, WebM, etc.)

## Installation Requirements

- Rust 1.56 or higher
- FFmpeg (for video merging and format conversion)

### Installing FFmpeg

#### Windows
Download and install from [FFmpeg website](https://ffmpeg.org/download.html)

#### macOS
```bash
brew install ffmpeg
```

#### Ubuntu/Debian
```bash
sudo apt update
sudo apt install ffmpeg
```

## Installation

1. Clone the repository:
```bash
git clone https://github.com/yourusername/web-video-crawler.git
cd web-video-crawler
```

2. Build the project:
```bash
cargo build --release
```

## Usage

### Download Videos

```bash
# Basic usage
./target/release/web-video-crawler download [video_url]

# Specify output filename
./target/release/web-video-crawler download [video_url] -o video.mp4

# Specify video quality
./target/release/web-video-crawler download [video_url] -q 1080p

# Specify output format
./target/release/web-video-crawler download [video_url] -f mkv
```

### View Video Information

```bash
./target/release/web-video-crawler info [video_url]
```

### Command Line Arguments

#### download command

- `url`: Video URL (required)
- `-o, --output`: Output file path
- `-q, --quality`: Video quality (best, ultrahd, fullhd, hd, sd, low, lowest), defaults to best
- `-f, --format`: Output format (mp4, mkv, webm), defaults to mp4
- `--no-merge`: Do not merge audio and video streams
- `--keep-files`: Keep temporary files

#### info command

- `url`: Video URL (required)

## Configuration

The tool can be customized through a configuration file, which should be placed in the `.web-video-crawler/config.json` file in the user's home directory.

## Technical Architecture

This tool uses a modular design, mainly including the following modules:

- **Platform Adapters**: Dedicated parsers for each video platform
- **Downloaders**: Support for multiple download protocols (HTTP, M3U8, DASH)
- **Merger**: Uses FFmpeg to merge segmented videos
- **Utility Modules**: Provides general functions such as HTTP requests and file processing

## Disclaimer

This tool is for learning and technical research purposes only. Users should comply with the terms of service of each platform and copyright laws, and must not use it for any commercial purposes or activities that infringe on the copyrights of others. The author is not responsible for users' use of this tool, including but not limited to copyright disputes, account bans, and other consequences.

Please observe the following when using this tool:
1. Only download video content for which you own the copyright or which is explicitly allowed to be downloaded
2. Comply with the terms of service and robots.txt protocols of each video platform
3. Do not make overly frequent requests to the same platform to avoid putting pressure on the platform's servers
4. Respect the copyrights of creators and use downloaded content reasonably

## Contributing

Issues and Pull Requests are welcome to improve this project.

## License

This project is licensed under the MIT License. See the [LICENSE](LICENSE) file for details.