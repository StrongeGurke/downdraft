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
    Torrent,
    Usenet,
    /// From a web page, with yt-dlp.
    Video,
    /// Runs at a cloud provider; only its progress is tracked here.
    Remote,
}

impl Kind {
    /// Kinds that need the one-time consent.
    pub fn is_p2p(self) -> bool {
        matches!(self, Kind::Torrent | Kind::Usenet)
    }
}

/// A file that describes a download instead of being one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Torrent,
    Nzb,
}

/// The way traffic takes, see `net`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Route {
    #[default]
    Direct,
    Vpn,
    Proxy,
    Tor,
}

impl Route {
    pub fn as_str(self) -> &'static str {
        match self {
            Route::Direct => "direct",
            Route::Vpn => "vpn",
            Route::Proxy => "proxy",
            Route::Tor => "tor",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Route::Direct, Route::Vpn, Route::Proxy, Route::Tor].into_iter().find(|r| r.as_str() == s)
    }
}

/// What an active download is busy with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    #[default]
    Transfer,
    /// Starting Tor, looking for the torrent's metadata and the like.
    Connecting,
    /// Waiting for a cloud provider.
    Cloud,
    Verifying,
    Repairing,
    Extracting,
    Scanning,
    /// Joining picture and sound or changing the format.
    Converting,
    Uploading,
}

/// How long a finished torrent is shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SeedMode {
    #[default]
    Never,
    /// Until a multiple of its size has been uploaded.
    Ratio,
    Time,
    Always,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SeedRule {
    pub mode: SeedMode,
    pub ratio: f32,
    pub hours: u32,
}

impl Default for SeedRule {
    fn default() -> Self {
        Self { mode: SeedMode::Never, ratio: 1.0, hours: 24 }
    }
}

/// Rule for all torrents with a tracker of this site.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SeedSite {
    pub host: String,
    pub rule: SeedRule,
}

/// Wishes for videos from web pages.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct VideoOptions {
    /// `best`, a height such as `1080`, or `audio`.
    pub quality: String,
    /// `auto`, `mp4` or `mkv`.
    pub container: String,
    /// `best`, `mp3`, `m4a`, `opus` or `flac`.
    pub audio: String,
    pub subtitles: bool,
    pub languages: String,
    pub metadata: bool,
}

impl Default for VideoOptions {
    fn default() -> Self {
        Self {
            quality: "best".into(),
            container: "mp4".into(),
            audio: "mp3".into(),
            subtitles: false,
            languages: "en.*,de.*".into(),
            metadata: true,
        }
    }
}

/// What VirusTotal knows about a file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Report {
    /// Scanners that object to it.
    pub flagged: u32,
    pub total: u32,
    pub hash: String,
}

impl Report {
    /// One or two out of seventy are usually wrong.
    pub fn is_threat(&self) -> bool {
        self.flagged >= 3
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reputation {
    #[default]
    Off,
    /// Only sends the checksum.
    Lookup,
    /// Also uploads files nobody has checked before.
    Upload,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FileEntry {
    pub path: String,
    pub size: u64,
    pub done: u64,
    pub selected: bool,
}

/// A file at a cloud provider. Its address is requested anew for every start,
/// because such links expire and contain credentials.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Origin {
    pub account: String,
    /// Provider specific.
    pub reference: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanState {
    Clean,
    Threat,
    /// No scanner available or it reported an error.
    Unknown,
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
    /// Overrides the route from the settings.
    pub route: Option<Route>,
    pub origin: Option<Origin>,
    /// Account that shall process this download.
    pub account: Option<String>,
    /// Id of the running job at that provider.
    pub remote_id: Option<String>,
    /// Leave the result at the provider.
    pub keep: bool,
    /// Additionally move it to permanent storage there.
    pub airlock: bool,
    /// Destination the finished download is copied to.
    pub upload: Option<String>,
    /// Contents of a torrent or NZB.
    pub files: Vec<FileEntry>,
    pub uploaded: u64,
    pub scan: Option<ScanState>,
    pub report: Option<Report>,
    /// Is being shared or will be as soon as there is a free place.
    pub seeding: bool,
    pub seeded_ms: u64,
    /// Overrides the rules from the settings.
    pub seed_rule: Option<SeedRule>,
    pub video: Option<VideoOptions>,
    /// The local copy is gone because it was moved to a cloud storage.
    pub moved: bool,
    /// Vanishes from the list once finished.
    pub incognito: bool,
    pub error: Option<Failure>,
    pub added_at: i64,
    pub completed_at: Option<i64>,
    #[serde(skip_deserializing)]
    pub stage: Stage,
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
        self.remote_id = None;
        self.uploaded = 0;
        self.scan = None;
        self.report = None;
        self.seeding = false;
        self.seeded_ms = 0;
        self.moved = false;
        self.files.iter_mut().for_each(|f| f.done = 0);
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

/// What happens to a finished file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AfterAction {
    #[default]
    None,
    Open,
    Reveal,
    Extract,
}

/// How the browser extension treats a file type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserRule {
    /// Follow the general setting.
    #[default]
    Default,
    Ask,
    Start,
    Ignore,
}

/// A file type with its own rules.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Category {
    pub id: String,
    /// Empty for built-in types, which the UI translates.
    pub name: String,
    pub extensions: Vec<String>,
    /// Relative to the download folder unless absolute.
    pub dir: PathBuf,
    /// Use the folder even if folders per type are turned off.
    pub own_dir: bool,
    pub connections: Option<u32>,
    pub speed_limit: u64,
    pub queue: Option<String>,
    pub route: Option<Route>,
    pub scan: bool,
    pub after: AfterAction,
    pub browser: BrowserRule,
    pub upload: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanMode {
    Off,
    /// Only types with the `scan` flag.
    #[default]
    Selected,
    All,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TorrentSettings {
    /// Find peers without trackers. Never used with a proxy or Tor.
    pub dht: bool,
    /// Give data back while downloading.
    pub upload: bool,
    /// Bytes per second, 0 is unlimited.
    pub upload_limit: u64,
    pub peers: usize,
    pub seed: SeedRule,
    pub seed_sites: Vec<SeedSite>,
    /// Torrents that are shared at the same time.
    pub max_seeding: usize,
}

impl Default for TorrentSettings {
    fn default() -> Self {
        Self {
            dht: true,
            upload: true,
            upload_limit: 1024 * 1024,
            peers: 80,
            seed: SeedRule::default(),
            seed_sites: Vec::new(),
            max_seeding: 5,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct NewsServer {
    pub id: String,
    pub host: String,
    pub port: u16,
    pub tls: bool,
    pub username: String,
    pub connections: usize,
    /// Only asked for articles the others do not have.
    pub backup: bool,
    pub enabled: bool,
}

impl Default for NewsServer {
    fn default() -> Self {
        Self {
            id: String::new(),
            host: String::new(),
            port: 563,
            tls: true,
            username: String::new(),
            connections: 10,
            backup: false,
            enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UsenetSettings {
    pub servers: Vec<NewsServer>,
    pub repair: bool,
    pub extract: bool,
    /// Remove archives and repair files after unpacking.
    pub cleanup: bool,
}

impl Default for UsenetSettings {
    fn default() -> Self {
        Self { servers: Vec::new(), repair: true, extract: true, cleanup: true }
    }
}

/// An account at a cloud download service. Its key is kept in the vault.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub provider: String,
    pub name: String,
    /// Fetch links of file hosts through this account when it supports them.
    pub links: bool,
}

/// Cloud storage finished downloads can be copied to.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Destination {
    pub id: String,
    pub name: String,
    /// `proton` or the rclone backend, for example `drive`.
    pub kind: String,
    pub path: String,
    pub delete_local: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Privacy {
    /// Refuse unencrypted downloads.
    pub https_only: bool,
    pub send_referrer: bool,
    /// Remove tracking parameters such as `utm_source` from addresses.
    pub strip_tracking: bool,
    /// Days finished downloads stay in the list, 0 keeps them.
    pub history_days: u32,
    pub clear_on_exit: bool,
    /// Leave file names out of notifications.
    pub private_notifications: bool,
    /// Ask before programs and disguised files are opened.
    pub warn_risky: bool,
}

impl Default for Privacy {
    fn default() -> Self {
        Self {
            https_only: false,
            send_referrer: true,
            strip_tracking: true,
            history_days: 0,
            clear_on_exit: false,
            private_notifications: false,
            warn_risky: true,
        }
    }
}

/// Proof that the user has accepted the terms for torrents and Usenet.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Consent {
    /// Version of the text that was shown.
    pub version: u32,
    pub at: i64,
}

/// Raise when the meaning of the disclaimer changes, so it is shown again.
pub const CONSENT_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// Raised when defaults change, see [`Settings::migrate`].
    pub version: u32,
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
    pub route: Route,
    /// Torrents and Usenet.
    pub p2p_route: Route,
    /// Only matters for [`Route::Direct`].
    pub use_system_proxy: bool,
    pub proxy_url: String,
    /// Empty picks the active VPN adapter.
    pub vpn_interface: String,
    pub torrent: TorrentSettings,
    pub usenet: UsenetSettings,
    pub accounts: Vec<Account>,
    pub destinations: Vec<Destination>,
    pub scan: ScanMode,
    /// VirusTotal, needs a key.
    pub reputation: Reputation,
    pub video: VideoOptions,
    /// Account that takes torrents and Usenet unless told otherwise, empty for
    /// this computer.
    pub cloud_first: String,
    /// Whether they stay there.
    pub cloud_keep: bool,
    pub privacy: Privacy,
    pub consent: Consent,
    pub watch_clipboard: bool,
    pub notifications: bool,
    pub close_to_tray: bool,
    pub autostart: bool,
    pub auto_update: bool,
    pub theme: String,
    pub accent: String,
    /// `full`, `reduced` or `off`.
    pub effects: String,
    pub mascot: bool,
    pub language: String,
    pub browser_integration: bool,
    /// Ask before starting downloads that were caught by the browser extension.
    pub confirm_browser: bool,
    /// The first-run dialog has been completed.
    pub welcomed: bool,
}

pub const MAX_CONNECTIONS: u32 = 32;
const VERSION: u32 = 3;
/// What a common browser sends. A name of our own would make every download
/// recognizable.
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0";

fn default_categories() -> Vec<Category> {
    let cat = |id: &str, dir: &str, scan: bool, ext: &str| Category {
        id: id.into(),
        extensions: ext.split(' ').map(Into::into).collect(),
        dir: dir.into(),
        scan,
        ..Category::default()
    };
    vec![
        cat("video", "Video", false, "mp4 mkv webm avi mov wmv flv m4v mpg mpeg ts m2ts m3u8 3gp ogv vob"),
        cat("audio", "Music", false, "mp3 flac wav aac ogg m4a m4b opus wma aiff alac mid midi"),
        cat("image", "Images", false, "jpg jpeg png gif webp bmp svg tif tiff avif heic jxl psd raw dng cr2 nef ico"),
        cat(
            "document",
            "Documents",
            true,
            "pdf doc docx docm xls xlsx xlsm ppt pptx pptm odt ods odp txt md rtf tex pages key numbers",
        ),
        cat("ebook", "E-Books", false, "epub mobi azw azw3 fb2 cbz cbr djvu"),
        cat("archive", "Archives", true, "zip rar 7z tar gz bz2 xz zst tgz txz cab lz4"),
        cat("disk", "Disk Images", true, "iso img vhd vhdx vmdk qcow2 ova"),
        cat("program", "Programs", true, "exe msi msix msixbundle appx apk xapk dmg pkg deb rpm jar appimage bat cmd ps1 vbs"),
        cat("subtitle", "Subtitles", false, "srt ass ssa vtt sub"),
        cat("font", "Fonts", false, "ttf otf woff woff2"),
        cat("data", "Data", false, "json xml csv tsv yaml yml sql db sqlite parquet log"),
        cat("model", "3D Models", false, "stl obj fbx blend step stp 3mf gltf glb dwg dxf"),
        cat("torrent", "Torrents", false, "torrent nzb"),
    ]
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: VERSION,
            download_dir: PathBuf::new(),
            use_category_dirs: false,
            categories: default_categories(),
            max_active: 4,
            connections: 8,
            retries: 6,
            limit_enabled: false,
            speed_limit: 5 * 1024 * 1024,
            user_agent: USER_AGENT.into(),
            route: Route::Direct,
            p2p_route: Route::Direct,
            use_system_proxy: true,
            proxy_url: String::new(),
            vpn_interface: String::new(),
            torrent: TorrentSettings::default(),
            usenet: UsenetSettings::default(),
            accounts: Vec::new(),
            destinations: Vec::new(),
            scan: ScanMode::Selected,
            reputation: Reputation::Off,
            video: VideoOptions::default(),
            cloud_first: String::new(),
            cloud_keep: false,
            privacy: Privacy::default(),
            consent: Consent::default(),
            watch_clipboard: true,
            notifications: true,
            close_to_tray: true,
            autostart: false,
            auto_update: true,
            theme: "dark".into(),
            accent: "leaf".into(),
            effects: "full".into(),
            mascot: true,
            language: "en".into(),
            browser_integration: true,
            confirm_browser: true,
            welcomed: false,
        }
    }
}

/// Upgrades the JSON of version 0.1. Values the user has changed stay; those
/// still at the old default move to the new one.
pub fn migrate(v: &mut serde_json::Value) {
    use serde_json::{json, Value};
    let Some(s) = v.as_object_mut() else { return };
    let version = s.get("version").and_then(Value::as_u64).unwrap_or(1);
    if version < 3 && s.get("accent") == Some(&json!("current")) {
        s.remove("accent");
    }
    s.insert("version".into(), json!(VERSION));
    if version >= 2 {
        return;
    }
    for (key, old) in [("useCategoryDirs", json!(true)), ("theme", json!("system")), ("language", json!("system"))] {
        if s.get(key) == Some(&old) {
            s.remove(key);
        }
    }
    if s.get("userAgent").and_then(Value::as_str).is_some_and(|a| a.contains("Downdraft/")) {
        s.remove("userAgent");
    }
    match s.remove("proxyMode").as_ref().and_then(Value::as_str) {
        Some("manual") => drop(s.insert("route".into(), json!("proxy"))),
        Some("none") => drop(s.insert("useSystemProxy".into(), json!(false))),
        _ => {}
    }
    // Add new types and rules, but keep folders and extensions as they were.
    if let Some(Value::Array(old)) = s.get_mut("categories") {
        let used: Vec<String> = old
            .iter()
            .filter_map(|c| c.get("extensions")?.as_array())
            .flatten()
            .filter_map(|e| e.as_str().map(str::to_owned))
            .collect();
        for mut new in default_categories() {
            match old.iter_mut().find(|c| c.get("id").and_then(Value::as_str) == Some(&new.id)) {
                Some(c) => c["scan"] = json!(new.scan),
                None => {
                    new.extensions.retain(|e| !used.contains(e));
                    old.push(json!(new));
                }
            }
        }
    }
}

/// Reasons to think twice before opening a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Risk {
    /// Can run code.
    Program,
    /// Pretends to be something else, for example `photo.jpg.exe`.
    Disguised,
    /// Several scanners at VirusTotal object to it.
    Flagged,
}

pub fn risk(file_name: &str) -> Option<Risk> {
    const RUNNABLE: &str =
        " exe com scr pif msi msix msixbundle appx appinstaller bat cmd ps1 psm1 vbs vbe js jse wsf wsh hta cpl jar lnk \
         url reg inf scf chm gadget application xll docm xlsm pptm iso img vhd vhdx ";
    let name = file_name.to_ascii_lowercase();
    let mut parts = name.contains('.').then(|| name.rsplit('.'))?;
    let known = |e: &str| !e.is_empty() && RUNNABLE.split(' ').any(|r| r == e);
    let ext = parts.next().filter(|e| known(e))?;
    let harmless =
        ["pdf", "doc", "docx", "xls", "xlsx", "txt", "jpg", "jpeg", "png", "gif", "mp3", "mp4", "mkv", "avi", "zip", "rar"];
    // Many spaces push the real extension out of sight.
    let inner = parts.next().unwrap_or("").trim_end();
    let padded = name.contains("      ");
    Some(if (harmless.contains(&inner) && ext != inner) || padded { Risk::Disguised } else { Risk::Program })
}

impl Settings {
    pub const OTHER: &'static str = "other";

    pub fn category_of(&self, file_name: &str) -> &str {
        let ext = file_name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        self.categories.iter().find(|c| c.extensions.contains(&ext)).map_or(Self::OTHER, |c| &c.id)
    }

    pub fn category(&self, id: &str) -> Option<&Category> {
        self.categories.iter().find(|c| c.id == id)
    }

    pub fn dir_for(&self, category: &str) -> PathBuf {
        match self.category(category) {
            Some(c) if self.use_category_dirs || c.own_dir => self.download_dir.join(&c.dir),
            _ => self.download_dir.clone(),
        }
    }

    pub fn consented(&self) -> bool {
        self.consent.version >= CONSENT_VERSION
    }

    pub fn route_for(&self, item: &Item) -> Route {
        let general = if item.kind.is_p2p() { self.p2p_route } else { self.route };
        item.route.or(self.category(&item.category).and_then(|c| c.route)).unwrap_or(general)
    }

    pub fn scans(&self, category: &str) -> bool {
        match self.scan {
            ScanMode::Off => false,
            ScanMode::All => true,
            // Unknown types could be anything.
            ScanMode::Selected => self.category(category).is_none_or(|c| c.scan),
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
    pub stage: Stage,
    /// Bytes per second, torrents only.
    pub upload_speed: u64,
    pub uploaded: u64,
    /// Progress of the current stage in percent, if it is not the transfer.
    pub percent: Option<u8>,
    /// Bytes per file; left out for very long lists.
    pub files: Vec<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeedProgress {
    pub id: Id,
    pub speed: u64,
    pub uploaded: u64,
    pub peers: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "camelCase")]
pub enum Event {
    Item(Box<Item>),
    Removed(Id),
    Progress(Vec<Progress>),
    Seeds(Vec<SeedProgress>),
    /// The user has to sign in on this page.
    SignInPage(String),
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
    /// An optional component is being installed.
    Component {
        id: String,
        received: u64,
        done: bool,
        error: Option<Failure>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_risky_files() {
        assert_eq!(
            ["a.exe", "a.PDF.exe", "a.jpg      .scr"].map(risk),
            [Some(Risk::Program), Some(Risk::Disguised), Some(Risk::Disguised)]
        );
        assert_eq!(["a.pdf", "noext", "a.tar.gz", "a.", "exe"].map(risk), [None; 5]);
    }
}
