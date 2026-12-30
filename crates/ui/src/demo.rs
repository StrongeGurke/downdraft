//! Example data for pictures and tests of the window, without an engine.

use crate::{
    app::{App, Dialog, Inbox, Link, Live, Tone, View, HISTORY},
    protocol::{Ask, Line, Loaded, Request, Tool},
    search, settings, stats,
};
use downdraft_engine::*;
use eframe::egui;
use serde_json::json;

const MB: u64 = 1 << 20;

fn item(id: Id, name: &str, kind: &str, mb: f64, site: &str) -> Item {
    let total = (mb * MB as f64) as u64;
    Item {
        id,
        file_name: name.into(),
        url: format!("https://{site}/{name}"),
        category: kind.into(),
        queue: MAIN_QUEUE.into(),
        dir: "D:\\Downloads".into(),
        status: Status::Completed,
        total: Some(total),
        downloaded: total,
        resumable: Some(true),
        added_at: 1_796_000_000_000 - id as i64 * 2_820_000,
        completed_at: Some(1_796_000_900_000 - id as i64 * 2_820_000),
        info: Info { site: site.into(), ..Info::default() },
        stats: started(),
        ..Item::default()
    }
}

fn started() -> Stats {
    let mut s = Stats::default();
    (s.starts, s.started_at) = (1, Some(1_796_000_000_000));
    s
}

fn wave(n: usize, k: f32) -> f32 {
    let x = n as f32;
    1.0 + 0.22 * (x / 7.0 + k).sin() + 0.09 * (x / 2.3 + k * 2.0).sin()
}

fn running(mut i: Item, share: f64, parts: u64) -> Item {
    let total = i.total.unwrap();
    i.status = Status::Active;
    i.completed_at = None;
    let step = total / parts;
    i.segments = (0..parts)
        .map(|n| {
            let part = share * (0.72 + 0.5 * (0.5 + 0.5 * ((n * 7 + i.id) as f64).sin()));
            Segment {
                start: n * step,
                pos: n * step + (step as f64 * part.min(1.0)) as u64,
                end: if n + 1 == parts { total } else { (n + 1) * step },
            }
        })
        .collect();
    i.downloaded = i.segments.iter().map(|s| s.pos - s.start).sum();
    for n in 0..200 {
        i.stats.second((21.0 * MB as f32 * wave(n, i.id as f32)) as u64, (24.0 * MB as f32 * wave(n, i.id as f32)) as u64, 8);
    }
    i
}

pub fn items() -> Vec<Item> {
    let mut iso = running(item(1, "debian-13.2.0-amd64-DVD-1.iso", "disk", 37_900.0, "debian.org"), 0.6, 1);
    iso.kind = Kind::Torrent;
    iso.segments.clear();
    iso.uploaded = 412 * MB;
    iso.info = Info {
        site: "debian.org".into(),
        hash: "a94a8fe5ccb19ba61c4c0873d391e987982fbbd3".into(),
        created_by: "mktorrent 1.1".into(),
        description: "Debian CD from cdimage.debian.org".into(),
        published: "2026-03-14".into(),
        pieces: Some(9475),
        piece_size: Some(4 << 20),
        trackers: 2,
        ..Info::default()
    };
    let file = |path: &str, size: u64| FileEntry { path: path.into(), size, done: size / 2, selected: true };
    iso.files = vec![file("debian-13.2.0-amd64-DVD-1.iso", 37_899 * MB), file("SHA256SUMS", 4096)];
    let mut film = running(item(2, "big-buck-bunny-2160p-60fps.mp4", "video", 6420.0, "archive.org"), 0.55, 8);
    film.info.content_type = "video/mp4".into();
    film.info.server = "nginx/1.29.1".into();
    let mut clip = item(3, "Sintel - Open Movie.mp4", "video", 340.0, "youtube.com");
    clip.kind = Kind::Video;
    clip.info.author = "Blender".into();
    let mut nzb = item(5, "open-street-tiles-2026.nzb", "archive", 2210.0, "");
    (nzb.kind, nzb.status, nzb.stage) = (Kind::Usenet, Status::Active, Stage::Repairing);
    let mut paused = item(7, "openstreetmap-europe.pbf", "other", 31_200.0, "download.geofabrik.de");
    (paused.status, paused.downloaded) = (Status::Paused, 9800 * MB);
    let mut failed = item(8, "annual-report-2026.pdf", "document", 14.2, "reports.example.org");
    (failed.status, failed.downloaded) = (Status::Failed, 3 * MB);
    failed.error = Some(Failure { code: "expired".into(), message: "HTTP 403".into() });
    let mut waiting = item(6, "field-recordings-vol-4.flac", "audio", 318.0, "bandcamp.com");
    (waiting.status, waiting.downloaded) = (Status::Queued, 0);
    let mut clean = item(9, "inkscape-1.5-x64.msi", "program", 118.0, "inkscape.org");
    clean.scan = Some(ScanState::Clean);
    let mut seeding = item(10, "fedora-workstation-44.iso", "disk", 2300.0, "fedoraproject.org");
    (seeding.kind, seeding.seeding, seeding.uploaded) = (Kind::Torrent, true, 1700 * MB);
    let mut cloud = item(11, "arch-linux-2026.12.01", "disk", 1210.0, "");
    (cloud.kind, cloud.keep) = (Kind::Remote, true);
    vec![
        iso,
        film,
        clip,
        running(item(4, "blender-5.1.0-windows-x64.zip", "archive", 4120.0, "download.blender.org"), 0.62, 8),
        nzb,
        waiting,
        paused,
        failed,
        clean,
        seeding,
        cloud,
        item(12, "sensor-log-2026-11.csv", "data", 38.4, "data.example.net"),
    ]
}

fn tools() -> Vec<Tool> {
    let one = |id: &str, name: &str, version: &str, publisher: &str, license: &str, mb: u64, installed: bool| Tool {
        id: id.into(),
        name: name.into(),
        version: version.into(),
        publisher: publisher.into(),
        license: license.into(),
        size: mb * MB,
        installed,
        external: false,
    };
    vec![
        one("tor", "Tor Expert Bundle", "16.0.4", "The Tor Project", "BSD-3-Clause", 23, false),
        one("7zip", "7-Zip", "26.06", "Igor Pavlov", "LGPL-2.1", 2, true),
        one("rclone", "rclone", "1.76.1", "Nick Craig-Wood", "MIT", 30, true),
        one("proton", "Proton Drive CLI", "0.9.0", "Proton AG", "MIT", 97, false),
        one("yt-dlp", "yt-dlp", "2026.12.12", "yt-dlp", "Unlicense", 23, false),
        one("ffmpeg", "FFmpeg", "9.1", "Gyan Doshi, FFmpeg", "GPL-3.0", 114, false),
        one("deno", "Deno", "2.9.10", "Deno Land", "MIT", 42, false),
    ]
}

fn detail(id: Id) -> Detail {
    if id != 1 {
        return Detail::default();
    }
    let peer = |address: &str, country: &str, client: &str, down: u64, up: u64, pieces: u32| Peer {
        address: address.into(),
        country: country.into(),
        client: client.into(),
        connection: "tcp".into(),
        down: down * MB,
        up: up * MB,
        pieces,
        errors: u32::from(pieces % 5 == 1),
    };
    Detail {
        peers: vec![
            peer("203.0.113.20:51413", "DE", "qBittorrent 5.2.1", 4210, 12, 1052),
            peer("198.51.100.7:6881", "NL", "Transmission 4.1", 3120, 88, 780),
            peer("192.0.2.144:26881", "JP", "libtorrent 2.0.12", 2044, 3, 511),
            peer("203.0.113.201:50000", "US", "qBittorrent 5.1.0", 1630, 140, 407),
            peer("198.51.100.99:6889", "BR", "Deluge 2.2.0", 902, 61, 225),
            peer("192.0.2.17:16881", "SE", "rtorrent 0.15", 511, 0, 127),
            peer("203.0.113.77:41200", "FR", "qBittorrent 5.2.1", 388, 24, 97),
            peer("[2001:db8::5c]:6881", "", "", 120, 2, 30),
        ],
        known_peers: 214,
        connecting: 11,
        dead: 38,
        pieces_done: 5305,
        piece_ms: Some(870),
        trackers: vec!["https://tracker.example.org".into(), "udp://open.example.net".into()],
        ..Detail::default()
    }
}

fn releases(source: &str) -> Vec<Release> {
    let one = |title: &str, mb: u64, seeders: u32, leechers: u32, day: &str, usenet: bool| Release {
        title: title.into(),
        size: Some(mb * MB),
        seeders: (!usenet).then_some(seeders),
        leechers: (!usenet).then_some(leechers),
        grabs: usenet.then_some(seeders),
        published: day.into(),
        usenet,
        link: title.len().to_string(),
        page: "https://example.org/1".into(),
        source: source.into(),
    };
    vec![
        one("Debian 13.2.0 amd64 DVD", 37_900, 1840, 62, "2026-11-15", false),
        one("Debian 13.2.0 amd64 netinst", 784, 960, 14, "2026-11-15", false),
        one("Debian Live 13.2.0 KDE", 3420, 412, 9, "2026-11-16", false),
        one("Debian 13 handbook, epub and pdf", 48, 75, 0, "2026-09-02", true),
        one("Debian 12.12 archive set", 71_200, 88, 5, "2026-08-30", false),
    ]
}

fn answer(ask: &Ask, settings: &Settings) -> Result<serde_json::Value, Failure> {
    let ok = |v: serde_json::Value| Ok(v);
    match ask {
        Ask::Load => ok(json!(Loaded {
            items: items(),
            queues: vec![
                Queue::default(),
                Queue { id: "night".into(), name: "Night shift".into(), running: false, ..Queue::default() }
            ],
            settings: settings.clone(),
            secrets: vec!["account:a1".into(), "indexer:i1".into()],
            version: env!("CARGO_PKG_VERSION").into(),
            has_scanner: true,
            tools: tools(),
            ..Loaded::default()
        })),
        Ask::Detail { id } => ok(json!(detail(*id))),
        Ask::Expand { text } => ok(json!(text.split_whitespace().collect::<Vec<_>>())),
        Ask::Search { indexer, .. } => ok(json!(releases(if indexer == "i1" { "Example indexer" } else { "" }))),
        Ask::Trackers { .. } => ok(json!(["udp://tracker.example.org:1337/announce"])),
        Ask::Library { .. } => ok(json!([
            { "id": "torrents/1", "name": "Example Linux 12 (all editions)", "size": 9400 * MB, "progress": 1.0, "ready": true, "airlocked": true, "tags": ["linux"],
              "files": [{ "path": "Example/intro.mp4", "size": 90 * MB, "reference": "1" }, { "path": "Example/disc.iso", "size": 9310 * MB, "reference": "2" }] },
            { "id": "torrents/2", "name": "Public domain film collection", "size": 21_800 * MB, "progress": 0.43, "speed": 61 * MB },
            { "id": "webdl/3", "name": "open-data-climate-1950-2026", "size": 3100 * MB, "progress": 1.0, "ready": true },
        ])),
        Ask::Probe { download } if download.url.starts_with("magnet:") => ok(json!(Probe {
            file_name: "Example Linux 12".into(),
            kind: Kind::Torrent,
            resumable: true,
            dir: "D:\\Downloads".into(),
            trackers: 3,
            files: ["disc-1.iso", "disc-2.iso", "docs/README.txt", "docs/SHA256SUMS"]
                .map(|p| FileEntry { path: p.into(), size: 700 * MB, done: 0, selected: true })
                .to_vec(),
            ..Probe::default()
        })),
        Ask::Probe { download } => ok(json!(Probe {
            file_name: download.url.rsplit('/').next().unwrap_or("").into(),
            total: Some(734 * MB),
            resumable: true,
            dir: "D:\\Downloads".into(),
            ..Probe::default()
        })),
        Ask::Logo { .. } => ok(json!(null)),
        Ask::History => ok(json!(records())),
        Ask::DiskSpace => ok(json!([412_000 * MB, 953_000 * MB])),
        Ask::Summary { .. } => ok(json!(downdraft_engine::Summary {
            completed: 42,
            failed: 3,
            bytes: 61 << 30,
            hosts: totals(&["downloads.example.org", "mirror.example.net", "files.example.com"]),
            queues: totals(&["main"]),
            categories: totals(&["video", "program", "archive"]),
            days: (0..14).map(|d| (20_000 + d, ((d * 7 % 11 + 2) as u64) << 29)).collect(),
        })),
        Ask::HostProfiles => ok(json!([])),
        Ask::Interfaces => ok(json!([])),
        _ => ok(json!(null)),
    }
}

/// Everything the window has asked for.
pub type Asked = std::rc::Rc<std::cell::RefCell<Vec<Ask>>>;

/// An app with everything in it, showing one of its views.
pub fn app(ctx: &egui::Context, view: &str, language: &str, theme: &str, asked: Asked) -> App {
    let mut s = Settings {
        download_dir: "D:\\Downloads".into(),
        welcomed: true,
        language: language.into(),
        theme: theme.into(),
        p2p_route: Route::Vpn,
        ..Settings::default()
    };
    s.consent.version = CONSENT_VERSION;
    s.torrent.seed = SeedRule { mode: SeedMode::Ratio, ratio: 1.5, hours: 24 };
    s.accounts = vec![
        Account { id: "a1".into(), provider: "torbox".into(), ..Account::default() },
        Account { id: "a2".into(), provider: "realdebrid".into(), links: true, ..Account::default() },
    ];
    s.indexers = vec![
        Indexer {
            id: "i1".into(),
            name: "Prowlarr".into(),
            url: "http://localhost:9696".into(),
            enabled: true,
            ..Indexer::default()
        },
        Indexer {
            id: "i2".into(),
            name: "Own feed".into(),
            kind: IndexerKind::Web,
            url: "https://example.org/rss?q={query}".into(),
            enabled: true,
            ..Indexer::default()
        },
    ];
    let rx = Inbox::default();
    let tx = rx.clone();
    let settings = s.clone();
    let send = move |r: &Request| {
        asked.borrow_mut().push(r.ask.clone());
        tx.push(Line::Answer(r.id, answer(&r.ask, &settings)));
    };
    let mut app = App::new(ctx, Link::new(Box::new(send), rx));
    app.demo = true;
    app.receive();
    for (id, mb) in [(1, 46.0), (2, 19.0), (4, 24.0)] {
        let history = (0..HISTORY).map(|n| mb * MB as f32 * wave(n, id as f32)).collect();
        app.live.insert(
            id,
            Live { speed: (mb * MB as f32) as u64, up: if id == 1 { MB } else { 0 }, connections: 8, percent: None, history },
        );
    }
    app.live.insert(5, Live { percent: Some(42), ..Live::default() });
    app.seeds.insert(10, SeedProgress { id: 10, speed: 700 << 10, uploaded: 1700 * MB, peers: 7 });
    app.now.history = (0..HISTORY).map(|n| if n < 8 { 0.0 } else { 89.0 * MB as f32 * wave(n, 0.0) }).collect();
    app.now.disk_history = app.now.history.iter().enumerate().map(|(n, v)| v * wave(n * 3, 1.0).min(1.02)).collect();
    (app.now.speed, app.now.disk, app.now.up, app.now.peak, app.now.left) = (89 * MB, 87 * MB, 1700 << 10, 112 * MB, Some(312.0));
    match view {
        "details" => (app.selection, app.details) = (vec![2], true),
        "compact" => app.settings.compact = true,
        "island" => app.island.open = true,
        "notice" => app.notify(crate::text::tf("tFailed", &["annual-report-2026.pdf"]), Tone::Bad, app.remedy(8)),
        "empty" => {
            app.items.clear();
            app.live.clear();
            app.seeds.clear();
            app.now = crate::app::Now::default();
        }
        "stats" => app.open(Dialog::Stats(Box::new(stats::State::new(1)))),
        "history" => app.open(Dialog::History(Box::default())),
        "history-list" => app.open(Dialog::History(Box::new(crate::history::State::list()))),
        "stats-http" => app.open(Dialog::Stats(Box::new(stats::State::new(2)))),
        "add" => app.open_add(vec!["magnet:?xt=urn:btih:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa&dn=Example".into()]),
        "cloud" => app.view = View::Cloud("a1".into()),
        "cloud-all" => app.view = View::Cloud(String::new()),
        "search" => {
            app.view = View::Search;
            app.search.query = "debian".into();
            search::start(&mut app);
        }
        "search-empty" => {
            app.settings.indexers.clear();
            app.view = View::Search;
        }
        "consent" => {
            app.settings.consent.version = 0;
            app.with_consent(crate::app::Then::Nothing);
        }
        "remove" => app.open(Dialog::Remove { ids: vec![9], files: false }),
        "queue" => app.open(Dialog::Queue {
            queue: Box::new(Queue {
                id: "n".into(),
                name: "Night shift".into(),
                schedule: Schedule { enabled: true, ..Schedule::default() },
                ..Queue::default()
            }),
            new: false,
        }),
        "setup" => app.open(Dialog::Setup(settings::State::default())),
        "selected" => app.selection = vec![2, 4],
        v => {
            if let Some(page) = v.strip_prefix("set-") {
                app.open_settings(page);
            }
        }
    }
    app
}

/// All views that can be shown.
pub const VIEWS: [&str; 34] = [
    "main",
    "details",
    "compact",
    "island",
    "notice",
    "empty",
    "stats",
    "stats-http",
    "add",
    "cloud",
    "cloud-all",
    "search",
    "search-empty",
    "consent",
    "remove",
    "queue",
    "setup",
    "selected",
    "set-general",
    "set-look",
    "set-transfers",
    "set-videos",
    "set-types",
    "set-privacy",
    "set-network",
    "set-p2p",
    "set-indexers",
    "set-clouds",
    "set-storage",
    "set-browser",
    "set-about",
    "set-focusPage",
    "history",
    "history-list",
];

fn totals(names: &[&str]) -> Vec<downdraft_engine::Total> {
    names
        .iter()
        .enumerate()
        .map(|(n, name)| downdraft_engine::Total {
            name: (*name).into(),
            count: 20 - n as u64 * 6,
            bytes: (30 - n as u64 * 9) << 30,
        })
        .collect()
}

fn records() -> Vec<downdraft_engine::Record> {
    ["Field recordings.flac", "setup-tools.exe", "Lecture 04.mp4", "dataset.zip"]
        .iter()
        .enumerate()
        .map(|(n, name)| downdraft_engine::Record {
            number: n as u64 + 1,
            at: 1_790_000_000_000 - n as i64 * 3_600_000,
            name: (*name).into(),
            url: format!("https://files.example.org/{name}"),
            host: "files.example.org".into(),
            category: "other".into(),
            queue: "main".into(),
            size: (n as u64 + 1) << 27,
            ok: n != 1,
            error: if n == 1 { "network".into() } else { String::new() },
            ..downdraft_engine::Record::default()
        })
        .collect()
}
