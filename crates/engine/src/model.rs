use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub type Id = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Queued,
    Active,
    Paused,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Http,
    Hls,
}

/// Half-open byte range `[start, end)`; everything before `pos` is on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    pub start: u64,
    pub pos: u64,
    pub end: u64,
}

impl Segment {
    pub fn remaining(&self) -> u64 {
        self.end.saturating_sub(self.pos)
    }
}

/// Never serialized as part of an [`Item`], see `secret.rs`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Secrets {
    pub username: String,
    pub password: String,
    pub cookie: String,
    pub headers: Vec<(String, String)>,
}

impl Secrets {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Item {
    pub id: Id,
    pub url: String,
    pub referer: Option<String>,
    pub user_agent: Option<String>,
    pub file_name: String,
    pub dir: PathBuf,
    /// Name and folder were not chosen by the user and may still change once
    /// the server has answered.
    pub auto_name: bool,
    pub auto_dir: bool,
    pub category: String,
    pub queue: String,
    pub kind: Kind,
    pub status: Status,
    pub total: Option<u64>,
    pub downloaded: u64,
    pub resumable: Option<bool>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub segments: Vec<Segment>,
    /// Finished media segments of an HLS stream.
    pub hls_done: usize,
    pub connections: Option<u32>,
    pub speed_limit: u64,
    /// `sha256:<hex>` or `md5:<hex>`.
    pub checksum: Option<String>,
    pub error: Option<Failure>,
    pub added_at: i64,
    pub completed_at: Option<i64>,
    #[serde(skip)]
    pub secrets: Secrets,
    /// Started by hand: ignores a stopped queue.
    #[serde(skip)]
    pub forced: bool,
}

impl Item {
    pub fn path(&self) -> PathBuf {
        self.dir.join(&self.file_name)
    }

    pub fn part_path(&self) -> PathBuf {
        self.dir.join(format!("{}.ddpart", self.file_name))
    }

    /// Forgets all transfer state so the next start begins from scratch.
    pub fn reset(&mut self) {
        self.total = None;
        self.downloaded = 0;
        self.resumable = None;
        self.etag = None;
        self.last_modified = None;
        self.segments.clear();
        self.hls_done = 0;
        self.error = None;
        self.completed_at = None;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Schedule {
    pub enabled: bool,
    pub start: String,
    pub stop: Option<String>,
    /// Monday first.
    pub days: [bool; 7],
}

impl Default for Schedule {
    fn default() -> Self {
        Self { enabled: false, start: "01:00".into(), stop: Some("07:00".into()), days: [true; 7] }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FinishAction {
    #[default]
    None,
    Exit,
    Sleep,
    Shutdown,
}

pub const MAIN_QUEUE: &str = "main";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Queue {
    pub id: String,
    pub name: String,
    pub running: bool,
    pub max_active: usize,
    pub schedule: Schedule,
    pub on_finish: FinishAction,
}

impl Default for Queue {
    fn default() -> Self {
        Self {
            id: MAIN_QUEUE.into(),
            name: "Main".into(),
            running: true,
            max_active: 3,
            schedule: Schedule::default(),
            on_finish: FinishAction::None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: String,
    pub extensions: Vec<String>,
    /// Relative to the download folder unless absolute.
    pub dir: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyMode {
    #[default]
    System,
    None,
    Manual,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub download_dir: PathBuf,
    pub use_category_dirs: bool,
    pub categories: Vec<Category>,
    pub max_active: usize,
    pub connections: u32,
    pub retries: u32,
    pub limit_enabled: bool,
    /// Bytes per second.
    pub speed_limit: u64,
    pub user_agent: String,
    pub proxy_mode: ProxyMode,
    pub proxy_url: String,
    pub watch_clipboard: bool,
    pub notifications: bool,
    pub close_to_tray: bool,
    pub autostart: bool,
    pub theme: String,
    pub accent: String,
    pub language: String,
    pub browser_integration: bool,
    pub browser_port: u16,
    pub browser_token: String,
    /// Ask before starting downloads that were caught by the browser extension.
    pub confirm_browser: bool,
}

pub const MAX_CONNECTIONS: u32 = 32;

impl Default for Settings {
    fn default() -> Self {
        let cat = |id: &str, dir: &str, ext: &str| Category {
            id: id.into(),
            extensions: ext.split(' ').map(Into::into).collect(),
            dir: dir.into(),
        };
        Self {
            download_dir: PathBuf::new(),
            use_category_dirs: true,
            categories: vec![
                cat("video", "Video", "mp4 mkv webm avi mov wmv flv m4v mpg mpeg ts m3u8 3gp"),
                cat("audio", "Music", "mp3 flac wav aac ogg m4a opus wma"),
                cat("image", "Images", "jpg jpeg png gif webp bmp svg tif tiff avif heic psd"),
                cat("document", "Documents", "pdf doc docx xls xlsx ppt pptx odt ods odp txt md epub csv rtf"),
                cat("archive", "Archives", "zip rar 7z tar gz bz2 xz zst tgz iso img"),
                cat("program", "Programs", "exe msi msix appx apk dmg deb rpm jar appimage"),
            ],
            max_active: 4,
            connections: 8,
            retries: 6,
            limit_enabled: false,
            speed_limit: 5 * 1024 * 1024,
            user_agent: concat!("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Downdraft/", env!("CARGO_PKG_VERSION")).into(),
            proxy_mode: ProxyMode::System,
            proxy_url: String::new(),
            watch_clipboard: true,
            notifications: true,
            close_to_tray: true,
            autostart: false,
            theme: "system".into(),
            accent: "current".into(),
            language: "system".into(),
            browser_integration: true,
            browser_port: 47615,
            browser_token: String::new(),
            confirm_browser: true,
        }
    }
}

impl Settings {
    pub const OTHER: &'static str = "other";

    pub fn category_of(&self, file_name: &str) -> &str {
        let ext = file_name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        self.categories.iter().find(|c| c.extensions.contains(&ext)).map_or(Self::OTHER, |c| &c.id)
    }

    pub fn dir_for(&self, category: &str) -> PathBuf {
        match self.categories.iter().find(|c| c.id == category) {
            Some(c) if self.use_category_dirs => self.download_dir.join(&c.dir),
            _ => self.download_dir.clone(),
        }
    }

    pub fn effective_limit(&self) -> u64 {
        if self.limit_enabled {
            self.speed_limit
        } else {
            0
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub id: Id,
    pub downloaded: u64,
    pub total: Option<u64>,
    /// Smoothed bytes per second.
    pub speed: u64,
    pub connections: u32,
    pub segments: Vec<Segment>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "camelCase")]
pub enum Event {
    Item(Box<Item>),
    Removed(Id),
    Progress(Vec<Progress>),
    Queues(Vec<Queue>),
    Settings(Box<Settings>),
    /// A download reached a final state by itself.
    Finished {
        id: Id,
        ok: bool,
    },
    QueueDone {
        queue: String,
        action: FinishAction,
    },
}
