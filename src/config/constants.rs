// User agent strings
pub const DEFAULT_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/91.0.4472.124 Safari/537.36";

// URL patterns for different platforms
pub const YOUTUBE_URL_PATTERNS: [&str; 4] = [
    "youtube.com/watch",
    "youtu.be/",
    "youtube.com/shorts/",
    "youtube.com/v/",
];

pub const BILIBILI_URL_PATTERNS: [&str; 2] = [
    "bilibili.com/video/",
    "b23.tv/",
];

pub const DOUYIN_URL_PATTERNS: [&str; 2] = [
    "douyin.com/video/",
    "v.douyin.com/",
];

pub const TENCENT_URL_PATTERNS: [&str; 2] = [
    "v.qq.com/",
    "m.v.qq.com/",
];

pub const IQIYI_URL_PATTERNS: [&str; 2] = [
    "iqiyi.com/v_",
    "iqiyi.com/w_",
];

pub const YOUKU_URL_PATTERNS: [&str; 2] = [
    "youku.com/video/id_",
    "v.youku.com/v_show/id_",
];

// HTTP request related constants
pub const DEFAULT_TIMEOUT_SECS: u64 = 30;
pub const DEFAULT_MAX_RETRIES: u32 = 3;
pub const DEFAULT_RETRY_DELAY_MS: u64 = 1000;

// Download related constants
pub const DEFAULT_CHUNK_SIZE: usize = 1024 * 1024; // 1MB
pub const DEFAULT_CONCURRENT_DOWNLOADS: usize = 5;
pub const DEFAULT_DOWNLOAD_DIR: &str = "./downloads";

// FFmpeg related constants
pub const FFMPEG_BIN: &str = "ffmpeg";
pub const FFPROBE_BIN: &str = "ffprobe";

// Rate limiting
pub const DEFAULT_REQUESTS_PER_MINUTE: u32 = 60;

// Proxy related constants
pub const DEFAULT_PROXY_TIMEOUT_SECS: u64 = 10;

// File extensions
pub const VIDEO_EXTENSIONS: [&str; 7] = [
    "mp4", "flv", "webm", "avi", "mkv", "ts", "mov",
];

// Temporary directory
pub const TEMP_DIR_PREFIX: &str = "web_video_crawler_";