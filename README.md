*中文*| [English](README_EN.md)
# Web Video Crawler

Web Video Crawler 是一个用 Rust 编写的多功能视频爬虫工具，支持从多个主流视频平台下载视频到本地。该工具能够自动处理分段视频并将其合并为完整的视频文件，同时具备反防盗链机制，能够绕过大多数网站的反爬虫措施。

## 支持的平台

- YouTube
- 哔哩哔哩 (Bilibili)
- 抖音 (Douyin)
- 腾讯视频 (Tencent Video)
- 爱奇艺 (iQiyi)
- 优酷 (Youku)

## 功能特点

- **多平台支持**: 支持从多个主流视频平台下载视频
- **自动合并**: 自动检测并合并分段视频（如 M3U8、DASH 格式）
- **反防盗链**: 内置防盗链绕过机制，提高下载成功率
- **高质量下载**: 支持多种视频质量选择
- **进度显示**: 实时显示下载进度和速度
- **并发下载**: 支持多线程并发下载，提高下载速度
- **格式转换**: 支持多种视频格式输出（MP4、MKV、WebM等）

## 安装要求

- Rust 1.56 或更高版本
- FFmpeg（用于视频合并和格式转换）

### 安装 FFmpeg

#### Windows
从 [FFmpeg官网](https://ffmpeg.org/download.html) 下载并安装

#### macOS
```bash
brew install ffmpeg
```

#### Ubuntu/Debian
```bash
sudo apt update
sudo apt install ffmpeg
```

## 安装

1. 克隆仓库：
```bash
git clone https://github.com/yourusername/web-video-crawler.git
cd web-video-crawler
```

2. 构建项目：
```bash
cargo build --release
```

## 使用方法

### 下载视频

```bash
# 基本用法
./target/release/web-video-crawler download [视频链接]

# 指定输出文件名
./target/release/web-video-crawler download [视频链接] -o video.mp4

# 指定视频质量
./target/release/web-video-crawler download [视频链接] -q 1080p

# 指定输出格式
./target/release/web-video-crawler download [视频链接] -f mkv
```

### 查看视频信息

```bash
./target/release/web-video-crawler info [视频链接]
```

### 命令行参数

#### download 命令

- `url`: 视频链接（必需）
- `-o, --output`: 输出文件路径
- `-q, --quality`: 视频质量（best, ultrahd, fullhd, hd, sd, low, lowest），默认为 best
- `-f, --format`: 输出格式（mp4, mkv, webm），默认为 mp4
- `--no-merge`: 不合并音视频流
- `--keep-files`: 保留临时文件

#### info 命令

- `url`: 视频链接（必需）

## 配置

工具可以通过配置文件进行自定义，配置文件应放在用户主目录下的 `.web-video-crawler/config.json` 文件中。

## 技术架构

本工具采用模块化设计，主要包含以下模块：

- **平台适配器**: 为每个视频平台提供专门的解析器
- **下载器**: 支持多种下载协议（HTTP、M3U8、DASH）
- **合并器**: 使用 FFmpeg 合并分段视频
- **工具模块**: 提供 HTTP 请求、文件处理等通用功能

## 免责声明

本工具仅供学习和技术研究目的使用。用户应遵守各平台的使用条款和版权法规，不得用于任何商业用途或侵犯他人版权的活动。作者不对用户使用本工具的行为负责，包括但不限于版权纠纷、账号封禁等后果。

请在使用本工具时：
1. 仅下载自己拥有版权或明确允许下载的视频内容
2. 遵守各视频平台的使用条款和robots.txt协议
3. 不要对同一平台进行过于频繁的请求，避免对平台服务器造成压力
4. 尊重创作者的版权，合理使用下载的内容

## 贡献

欢迎提交 Issue 和 Pull Request 来改进本项目。

## 许可证

本项目采用 MIT 许可证，详情请见 [LICENSE](LICENSE) 文件。