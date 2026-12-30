//! Torrents, built on librqbit. Every torrent gets a session of its own: they
//! share no peer id, no DHT node and no proxy circuit.

mod meta;
pub mod seed;
mod storage;

pub use meta::{info_hash, inspect, magnet_name, Torrent};

use crate::{
    job::Ctx,
    model::{Item, Route, Stage, TorrentSettings},
    net::Router,
    trackers, Error, Result,
};
use librqbit::{
    limits::LimitsConfig, AddTorrent, AddTorrentOptions, AddTorrentResponse, ConnectionOptions, DhtSessionConfig, Session,
    SessionOptions,
};
use std::{
    net::SocketAddr,
    num::NonZeroU32,
    path::PathBuf,
    sync::{atomic::Ordering::Relaxed, Arc},
    time::Duration,
};
use url::Url;

const DHT_NODES: [(&str, u16); 3] =
    [("dht.transmissionbt.com", 6881), ("router.bittorrent.com", 6881), ("dht.libtorrent.org", 25401)];

/// A session bound to one route.
struct Network {
    session: Arc<Session>,
    route: Route,
    router: Arc<Router>,
    /// Interface the session is pinned to.
    vpn: Option<u32>,
    _tor: Option<crate::net::tor::Lease>,
}

impl Network {
    async fn open(router: Arc<Router>, route: Route, t: &TorrentSettings, isolate: &str) -> Result<Self> {
        let lease = (route == Route::Tor).then(|| router.tor.lease());
        router.ready(route).await?;
        let vpn = if route == Route::Vpn { Some(router.vpn()?.index) } else { None };
        // UDP cannot pass a proxy. Anything that uses it would reveal the
        // real address and therefore stays off.
        let udp = matches!(route, Route::Direct | Route::Vpn);
        let dht = if t.dht && udp {
            let mut nodes = Vec::new();
            for (host, port) in DHT_NODES {
                match route {
                    Route::Vpn => nodes.extend(router.resolve_vpn(host).await.ok().map(|ip| format!("{ip}:{port}"))),
                    _ => nodes.push(format!("{host}:{port}")),
                }
            }
            Some(DhtSessionConfig { bootstrap_addrs: Some(nodes), port: None, persistence: None })
        } else {
            None
        };
        let proxy_url = match route {
            Route::Direct => None,
            _ => Some(router.socks_url(route, isolate).await?),
        };
        let opts = SessionOptions {
            dht,
            bind_device_name: vpn.map(|i| i.to_string()),
            peer_id: Some(peer_id()),
            // No listening socket: no open port and no firewall prompt.
            listen: None,
            connect: Some(ConnectionOptions { proxy_url, ..Default::default() }),
            peer_limit: Some(t.peers.clamp(5, 500)),
            disable_upload: !t.upload,
            disable_local_service_discovery: true,
            ipv4_only: route != Route::Direct,
            // Announce neither the program nor its version.
            client_name_and_version: Some(String::new()),
            ..Default::default()
        };
        let session = Session::new_with_opts(std::env::temp_dir(), opts).await.map_err(network)?;
        Ok(Self { session, route, router, vpn, _tor: lease })
    }

    /// Keeps the trackers this route can reach without a leak.
    async fn trackers(&self, all: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        for t in all {
            let Ok(mut url) = Url::parse(t) else { continue };
            match (url.scheme(), self.route) {
                ("http" | "https", _) | ("udp", Route::Direct) => out.push(t.clone()),
                ("udp", Route::Vpn) => {
                    // The library would ask the system resolver.
                    let Some(host) = url.host_str().map(str::to_owned) else { continue };
                    if let Ok(ip) = self.router.resolve_vpn(&host).await {
                        if url.set_host(Some(&ip.to_string())).is_ok() {
                            out.push(url.into());
                        }
                    }
                }
                _ => {}
            }
        }
        out.dedup();
        out
    }

    /// Whether the VPN is still the one the session was started with.
    fn intact(&self) -> bool {
        self.vpn.is_none_or(|index| self.router.vpn().is_ok_and(|v| v.index == index))
    }

    /// Asks peers for the contents of a magnet link.
    async fn resolve(&self, magnet: &str) -> Result<(Vec<u8>, Vec<SocketAddr>)> {
        let link = meta::magnet(magnet)?;
        let trackers = self.trackers(&link.trackers).await;
        if trackers.is_empty() && self.session.get_dht().is_none() {
            return Err(Error::Invalid("this magnet link has no tracker that can be reached through a proxy"));
        }
        let bare = meta::rebuild_magnet(&link, &trackers);
        let opts = AddTorrentOptions { list_only: true, ..Default::default() };
        match self.session.add_torrent(AddTorrent::from_url(bare), Some(opts)).await.map_err(network)? {
            AddTorrentResponse::ListOnly(r) => {
                // Remember all trackers, another route may be able to use them.
                let bytes = Torrent::parse(&r.torrent_bytes)?.with_trackers(&link.trackers)?;
                Ok((bytes, r.seen_peers))
            }
            _ => Err(Error::Network("unexpected answer from the swarm".into())),
        }
    }
}

impl Drop for Network {
    fn drop(&mut self) {
        // Stops all tasks that belong to the session.
        self.session.cancellation_token().cancel();
    }
}

/// Fetches the metadata for a magnet link without downloading anything.
pub async fn resolve_magnet(router: Arc<Router>, route: Route, t: &TorrentSettings, magnet: &str) -> Result<Vec<u8>> {
    let net = Network::open(router, route, t, &crate::random_hex(8)).await?;
    Ok(net.resolve(magnet).await?.0)
}

pub async fn run(ctx: &Ctx, item: &Item) -> Result<PathBuf> {
    ctx.live.set_stage(Stage::Connecting);
    let isolate = format!("t{}{}", item.id, crate::random_hex(4));
    let settings = &ctx.settings.torrent;
    let net = ctx.retry(|| Network::open(ctx.net.clone(), ctx.route, settings, &isolate)).await?;

    let source = ctx.source_path(item.id, "torrent");
    let (bytes, peers) = match std::fs::read(&source) {
        Ok(b) => (b, Vec::new()),
        Err(_) => {
            let found = ctx.cancellable(net.resolve(&item.url)).await??;
            ctx.write_source(item.id, "torrent", &found.0)?;
            found
        }
    };
    let torrent = Torrent::parse(&bytes)?;
    let engine = ctx.engine()?;
    engine.learn(item.id, &torrent);
    let all = trackers::join(&torrent.trackers, torrent.private, &item.secrets.trackers, &engine.trackers());
    let (root, files) = ctx.engine()?.apply_bundle(item.id, &torrent.name, torrent.files.clone())?;
    let _ = ctx.engine()?.save(false).await;
    let selected: Vec<usize> = files.iter().enumerate().filter(|(_, f)| f.selected).map(|(i, _)| i).collect();
    if selected.is_empty() {
        return Err(Error::Invalid("no file is selected"));
    }
    std::fs::create_dir_all(&root)?;

    let opts = AddTorrentOptions {
        only_files: Some(selected),
        overwrite: true,
        output_folder: Some(root.to_string_lossy().into_owned()),
        initial_peers: Some(peers).filter(|p| !p.is_empty()),
        ratelimits: LimitsConfig { upload_bps: bps(settings.upload_limit), download_bps: None },
        storage_factory: Some(storage::factory(root.clone(), &files)),
        trackers: Some(net.trackers(&all).await),
        ..Default::default()
    };
    let mut limit = ctx.live.allowance();
    net.session.ratelimits.set_download_bps(bps(limit));
    // The trackers are passed separately, already filtered for this route.
    let add = AddTorrent::from_bytes(torrent.with_trackers(&[])?);
    let handle = ctx
        .cancellable(net.session.add_torrent(add, Some(opts)))
        .await?
        .map_err(network)?
        .into_handle()
        .ok_or(Error::Invalid("the torrent could not be started"))?;

    *ctx.live.torrent.lock().unwrap() = Some(handle.clone());
    let mut last_down = 0;
    let result = loop {
        if ctx.cancellable(tokio::time::sleep(Duration::from_millis(300))).await.is_err() {
            break Err(Error::Cancelled);
        }
        if !net.intact() {
            break Err(Error::Unprotected);
        }
        let stats = handle.stats();
        if let Some(e) = stats.error {
            break Err(Error::Io(std::io::Error::other(e)));
        }
        let live = &ctx.live;
        live.set_stage(if handle.live().is_some() || stats.finished { Stage::Transfer } else { Stage::Verifying });
        live.written.store(stats.progress_bytes, Relaxed);
        live.uploaded.store(stats.uploaded_bytes, Relaxed);
        *live.files.lock().unwrap() = stats.file_progress;
        if let Some(l) = &stats.live {
            let down = l.snapshot.fetched_bytes;
            live.received.fetch_add(down.saturating_sub(last_down), Relaxed);
            last_down = down;
            live.connections.store(l.snapshot.peer_stats.live, Relaxed);
        }
        let wanted = live.allowance();
        if limit != wanted {
            net.session.ratelimits.set_download_bps(bps(wanted));
            limit = wanted;
        }
        if stats.finished {
            break Ok(root.clone());
        }
    };
    // Closes the files before anyone moves or deletes them.
    *ctx.live.torrent.lock().unwrap() = None;
    let _ = net.session.delete(handle.id().into(), false).await;
    net.session.stop().await;
    drop(handle);
    if result.is_ok() {
        let _ = std::fs::remove_dir_all(root.join(storage::SCRAPS));
    }
    result
}

fn bps(rate: u64) -> Option<NonZeroU32> {
    NonZeroU32::new(rate.min(u32::MAX.into()) as u32)
}

fn network(e: anyhow::Error) -> Error {
    Error::Network(format!("{e:#}").chars().take(300).collect())
}

/// Purely random: a prefix would name the program to every peer.
fn peer_id() -> librqbit_core::hash_id::Id20 {
    let mut id = [0u8; 20];
    getrandom::fill(&mut id).expect("the system has no random numbers");
    librqbit_core::hash_id::Id20::new(id)
}
