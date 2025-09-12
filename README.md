*中文*| [English](README_EN.md)

# 🎥 Web Video Crawler

[![Rust](https://img.shields.io/badge/rust-%23000000.svg?style=for-the-badge&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)

Web Video Crawler 是一个用 Rust 编写的高性能视频爬虫工具，支持从多个主流视频平台下载视频到本地。该工具采用现代化架构设计，具有高并发、低内存占用的特点，能够自动处理分段视频并将其合并为完整的视频文件。

## ✨ 支持的平台

- 🔴 **YouTube** - 支持多种清晰度选择
- 📺 **哔哩哔哩 (Bilibili)** - 支持普通视频和番剧
- 🎵 **抖音 (Douyin)** - 支持短视频下载
- 🎬 **腾讯视频 (Tencent Video)** - 支持电影电视剧
- 🎪 **爱奇艺 (iQiyi)** - 支持多种内容类型
- 📽️ **优酷 (Youku)** - 支持高清视频下载

## 🚀 功能特点

- 🌐 **多平台支持**: 支持从6个主流视频平台下载视频
- 🔗 **智能合并**: 自动检测并合并分段视频（M3U8、DASH 格式）
- 🛡️ **反防盗链**: 内置防盗链绕过机制，提高下载成功率
- 🎯 **高质量下载**: 支持多种视频质量选择（4K/1080p/720p等）
- 📊 **进度显示**: 实时显示下载进度和速度
- ⚡ **并发下载**: 支持多线程并发下载，大幅提升下载速度
- 🎨 **格式转换**: 支持多种视频格式输出（MP4、MKV、WebM等）
- 🔧 **配置灵活**: 支持自定义配置文件和命令行参数
- 💾 **内存优化**: 低内存占用，适合长时间运行

## 📋 系统要求

- **Rust**: 版本 1.70 或更高
- **FFmpeg**: 用于视频合并和格式转换
- **操作系统**: Windows / macOS / Linux

### 🔧 安装 FFmpeg

<details>
<summary>点击查看各平台安装方法</summary>

#### Windows
```powershell
# 使用 Chocolatey
choco install ffmpeg

# 或者从官网下载: https://ffmpeg.org/download.html
```

#### macOS
```bash
# 使用 Homebrew
brew install ffmpeg
```

#### Ubuntu/Debian
```bash
sudo apt update && sudo apt install ffmpeg
```

#### CentOS/RHEL
```bash
sudo yum install epel-release
sudo yum install ffmpeg ffmpeg-devel
```

</details>

## 📦 快速开始

### 方法一：从源码编译

```bash
# 1. 克隆仓库
git clone https://github.com/griffin.tao-ne/web-video-crawler.git
cd web-video-crawler

# 2. 构建项目（Release模式，性能最优）
cargo build --release

# 3. 运行程序
./target/release/web-video-crawler --help
```

### 方法二：直接运行（开发模式）

```bash
# 克隆仓库后直接运行
cargo run -- --help
```

## 🎯 使用方法

### 基本下载命令

```bash
# 下载视频到默认位置
./target/release/web-video-crawler download "https://www.youtube.com/watch?v=VIDEO_ID"

# 指定输出文件名和路径
./target/release/web-video-crawler download "VIDEO_URL" -o ~/Downloads/my_video.mp4

# 选择视频质量
./target/release/web-video-crawler download "VIDEO_URL" -q 1080p

# 指定输出格式
./target/release/web-video-crawler download "VIDEO_URL" -f mkv
```

### 高级用法

```bash
# 批量下载（从文件读取URL列表）
./target/release/web-video-crawler batch-download urls.txt

# 查看视频详细信息
./target/release/web-video-crawler info "VIDEO_URL"

# 仅下载音频
./target/release/web-video-crawler download "VIDEO_URL" --audio-only

# 设置并发下载线程数
./target/release/web-video-crawler download "VIDEO_URL" --threads 8
```

### 📜 命令行参数详解

<details>
<summary>点击查看详细参数说明</summary>

#### `download` 命令

| 参数 | 短参数 | 描述 | 默认值 | 示例 |
|------|--------|------|--------|------|
| `--output` | `-o` | 输出文件路径 | 自动生成 | `-o video.mp4` |
| `--quality` | `-q` | 视频质量 | `best` | `-q 1080p` |
| `--format` | `-f` | 输出格式 | `mp4` | `-f mkv` |
| `--threads` | `-t` | 下载线程数 | `4` | `-t 8` |
| `--audio-only` | `-a` | 仅下载音频 | `false` | `--audio-only` |
| `--no-merge` | | 不合并音视频 | `false` | `--no-merge` |
| `--keep-files` | | 保留临时文件 | `false` | `--keep-files` |

**质量选项**: `best`, `4k`, `1440p`, `1080p`, `720p`, `480p`, `360p`, `worst`

#### `info` 命令
- `url`: 视频链接（必需）- 显示视频的详细信息

#### `batch-download` 命令
- `file`: 包含URL列表的文件路径

</details>

## ⚙️ 配置文件

项目支持通过配置文件进行个性化设置。配置文件位置：`~/.web-video-crawler/config.json`

<details>
<summary>查看配置示例</summary>

```json
{
  "default_quality": "1080p",
  "default_format": "mp4",
  "default_output_dir": "~/Downloads/videos",
  "concurrent_downloads": 4,
  "retry_attempts": 3,
  "timeout_seconds": 30,
  "user_agents": {
    "youtube": "Mozilla/5.0 (compatible; crawler)",
    "bilibili": "Mozilla/5.0 (compatible; crawler)"
  },
  "proxy": {
    "enabled": false,
    "http": "http://proxy.example.com:8080",
    "https": "https://proxy.example.com:8080"
  }
}
```

</details>

## 🏗️ 项目架构

```
src/
├── main.rs              # 程序入口
├── config/              # 配置管理
│   ├── constants.rs     # 常量定义
│   └── settings.rs      # 配置处理
├── platforms/           # 平台适配器
│   ├── youtube.rs       # YouTube 支持
│   ├── bilibili.rs      # 哔哩哔哩支持
│   └── ...              # 其他平台
├── downloader/          # 下载引擎
│   ├── http_downloader.rs   # HTTP下载
│   ├── m3u8_downloader.rs   # M3U8流下载
│   └── dash_downloader.rs   # DASH格式下载
└── utils/               # 工具模块
    ├── file_utils.rs    # 文件处理
    └── http_utils.rs    # HTTP工具
```
