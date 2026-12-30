//! Shares finished torrents.
//!
//! The files are only ever read here. Whoever wants the data is contacted from
//! our side, so there is still no open port.

use super::{bps, network, storage, Network, Torrent};
use crate::{
    model::{Item, Route, SeedMode, SeedRule, Settings},
    net::Router,
    trackers, Error, Result,
};
use librqbit::{AddTorrent, AddTorrentOptions, ManagedTorrent};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU32, AtomicU64, Ordering::Relaxed},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;
use url::Url;

#[derive(Default)]
pub struct Live {
    pub uploaded: AtomicU64,
    pub speed: AtomicU64,
    pub peers: AtomicU32,
    pub millis: AtomicU64,
    /// Bytes per second for this torrent, 0 is unlimited.
    pub limit: AtomicU64,
    pub torrent: std::sync::Mutex<Option<Arc<ManagedTorrent>>>,
}

pub struct Job {
    pub item: Item,
    pub source: PathBuf,
    pub settings: Arc<Settings>,
    pub net: Arc<Router>,
    pub route: Route,
    pub live: Arc<Live>,
    pub cancel: CancellationToken,
    /// Trackers the user has added for all torrents.
    pub trackers: Vec<String>,
}

/// The rule for a torrent: its own, that of its site, or the general one.
pub fn rule(settings: &Settings, item: &Item, trackers: &[String]) -> SeedRule {
    if let Some(r) = &item.seed_rule {
        return r.clone();
    }
    let hosts: Vec<String> = trackers.iter().filter_map(|t| Some(Url::parse(t).ok()?.host_str()?.to_ascii_lowercase())).collect();
    let site = settings.torrent.seed_sites.iter().find(|s| {
        let want = s.host.trim().trim_start_matches("www.").to_ascii_lowercase();
        !want.is_empty() && hosts.iter().any(|h| *h == want || h.ends_with(&format!(".{want}")))
    });
    site.map_or_else(|| settings.torrent.seed.clone(), |s| s.rule.clone())
}

/// Whether enough has been given back.
pub fn done(rule: &SeedRule, size: u64, uploaded: u64, millis: u64) -> bool {
    match rule.mode {
        SeedMode::Never => true,
        SeedMode::Ratio => uploaded as f64 >= size as f64 * f64::from(rule.ratio),
        SeedMode::Time => millis >= u64::from(rule.hours) * 3_600_000,
        SeedMode::Always => false,
    }
}

/// Seeds until the rule is met. An error means it should be tried again later.
pub async fn run(job: &Job) -> Result<()> {
    let bytes = std::fs::read(&job.source).map_err(|_| Error::NotFound)?;
    let torrent = Torrent::parse(&bytes)?;
    let all = trackers::join(&torrent.trackers, torrent.private, &job.item.secrets.trackers, &job.trackers);
    let rule = rule(&job.settings, &job.item, &torrent.trackers);
    let path = job.item.path();
    let size = job.item.total.unwrap_or(0);
    let (root, names) = if path.is_dir() {
        (path, job.item.files.iter().map(|f| f.path.clone()).collect())
    } else {
        (job.item.dir.clone(), vec![job.item.file_name.clone()])
    };
    let mut options = job.settings.torrent.clone();
    options.upload = true;
    let isolate = format!("s{}{}", job.item.id, crate::random_hex(4));
    let net = Network::open(job.net.clone(), job.route, &options, &isolate).await?;
    let add = AddTorrentOptions {
        overwrite: true,
        output_folder: Some(root.to_string_lossy().into_owned()),
        storage_factory: Some(storage::read_only(root, names)),
        trackers: Some(net.trackers(&all).await),
        ..Default::default()
    };
    let handle = net
        .session
        .add_torrent(AddTorrent::from_bytes(torrent.with_trackers(&[])?), Some(add))
        .await
        .map_err(network)?
        .into_handle()
        .ok_or(Error::Invalid("the torrent could not be started"))?;
    *job.live.torrent.lock().unwrap() = Some(handle.clone());
    let (sent, spent) = (job.item.uploaded, job.item.seeded_ms);
    let start = Instant::now();
    let result = loop {
        tokio::select! {
            () = job.cancel.cancelled() => break Err(Error::Cancelled),
            () = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
        if !net.intact() {
            break Err(Error::Unprotected);
        }
        let stats = handle.stats();
        if stats.error.is_some() {
            break Err(Error::NotFound);
        }
        // The check has read everything. Missing data means the files were
        // changed, and downloading them again was not asked for.
        if stats.live.is_some() && !stats.finished {
            break Err(Error::NotFound);
        }
        let live = &job.live;
        let total = sent + stats.uploaded_bytes;
        live.speed.store(total.saturating_sub(live.uploaded.swap(total, Relaxed)), Relaxed);
        live.peers.store(stats.live.map_or(0, |l| l.snapshot.peer_stats.live), Relaxed);
        let millis = spent + start.elapsed().as_millis() as u64;
        live.millis.store(millis, Relaxed);
        net.session.ratelimits.set_upload_bps(bps(live.limit.load(Relaxed)));
        if done(&rule, size, total, millis) {
            break Ok(());
        }
    };
    *job.live.torrent.lock().unwrap() = None;
    let _ = net.session.delete(handle.id().into(), false).await;
    net.session.stop().await;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SeedSite;

    #[test]
    fn own_rules_win_over_sites_and_sites_over_the_default() {
        let r = |mode| SeedRule { mode, ..SeedRule::default() };
        let mut s = Settings::default();
        s.torrent.seed = r(SeedMode::Never);
        s.torrent.seed_sites = vec![SeedSite { host: "tracker.example".into(), rule: r(SeedMode::Always) }];
        let mut i = Item::default();
        let at = |u: &str| vec![u.to_owned()];
        assert_eq!(rule(&s, &i, &at("https://a.tracker.example/ann")).mode, SeedMode::Always);
        assert_eq!(rule(&s, &i, &at("https://nottracker.example/ann")).mode, SeedMode::Never);
        i.seed_rule = Some(r(SeedMode::Time));
        assert_eq!(rule(&s, &i, &at("https://tracker.example/ann")).mode, SeedMode::Time);
    }

    #[test]
    fn knows_when_it_is_enough() {
        let r = |mode| SeedRule { mode, ratio: 1.5, hours: 2 };
        assert!(done(&r(SeedMode::Ratio), 100, 150, 0) && !done(&r(SeedMode::Ratio), 100, 149, 9e9 as u64));
        assert!(done(&r(SeedMode::Time), 1, 0, 7_200_000) && !done(&r(SeedMode::Time), 1, 99, 7_199_999));
        assert!(!done(&r(SeedMode::Always), 1, 99, 1 << 60) && done(&r(SeedMode::Never), 1, 0, 0));
    }
}
