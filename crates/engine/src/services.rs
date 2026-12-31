//! Engine functions around the downloads: accounts, cloud storage, optional
//! components and checks of the network settings.

use crate::{
    archive, backup, components,
    engine::Engine,
    http,
    model::*,
    net,
    providers::{self, AccountInfo, Api, Availability, CacheState, Feed, Order, Remote, RemoteFile, SignIn},
    reputation::Checker,
    scan, search,
    storage::{self, Tools},
    stream, torrent, usenet, Component, Error, Result,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

const HOSTS_VALID: Duration = Duration::from_secs(12 * 3600);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentState {
    #[serde(flatten)]
    pub component: Component,
    pub installed: bool,
    /// Another installation on this computer is used instead.
    pub external: bool,
}

/// What the player asks for.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StreamWish {
    pub audio: Option<u32>,
    pub subtitle: Option<u32>,
    /// Index of the height at TorBox, for example 5 for 1080p.
    pub quality: Option<u32>,
    /// The file as it is, without converting.
    pub original: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StreamInfo {
    pub url: String,
    pub playlist: bool,
    pub original: bool,
    pub audios: Vec<String>,
    pub subtitles: Vec<String>,
}

/// How downloads on a route are connected right now.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RouteReport {
    pub route: Route,
    /// The route can be used.
    pub ready: bool,
    /// Adapter the traffic is bound to, only for VPN.
    pub interface: String,
    pub address: String,
    /// Proxy without its sign-in.
    pub proxy: String,
    /// Whether the proxy of Windows applies, only for direct.
    pub system_proxy: bool,
    /// Who looks up names: `system`, `vpn`, `proxy` or `tor`.
    pub dns: String,
    pub dns_servers: Vec<String>,
    /// The address the outside world sees.
    pub exit: String,
    pub tor: bool,
    pub millis: u64,
    /// Why it cannot be used.
    pub error: Option<Failure>,
}

/// How the outside world sees a route.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RouteCheck {
    pub ip: String,
    pub tor: bool,
}

impl Engine {
    // ---- secrets ----------------------------------------------------------

    pub(crate) fn secret(&self, key: &str) -> Option<String> {
        self.lock().vault.get(key).cloned()
    }

    /// Stores a key or password. An empty value removes it. There is no way
    /// to read it back from outside.
    pub fn set_secret(&self, key: &str, value: &str) -> Result<()> {
        if !["account:", "news:", "storage:", "service:", "indexer:"].iter().any(|p| key.starts_with(p)) || key.len() > 200 {
            return Err(Error::Invalid("unknown kind of secret"));
        }
        let mut i = self.lock();
        match value.trim() {
            "" => drop(i.vault.remove(key)),
            v => drop(i.vault.insert(key.into(), v.into())),
        }
        i.dirty = true;
        Ok(())
    }

    /// Names of the secrets that are set.
    pub fn secrets(&self) -> Vec<String> {
        self.lock().vault.keys().cloned().collect()
    }

    // ---- network ----------------------------------------------------------

    /// HTTP client that only ever uses `route`.
    pub(crate) async fn client_for(&self, route: Route, isolate: &str) -> Result<reqwest::Client> {
        if route == Route::Direct {
            return Ok(self.lock().client.clone());
        }
        self.net.ready(route).await?;
        let url = self.net.socks_url(route, isolate).await?;
        let settings = self.settings();
        http::build_client(&settings, Some(&url))
    }

    /// Local proxy that leads through `route`, for requests made outside of
    /// the engine. Direct connections do not need one.
    pub async fn proxy_for(&self, route: Route) -> Result<Option<String>> {
        if route == Route::Direct {
            return Ok(None);
        }
        self.net.ready(route).await?;
        self.net.socks_url(route, "app").await.map(Some)
    }

    /// Whether there is something at an address of our own project.
    pub async fn exists(&self, url: &str) -> bool {
        let Ok(client) = self.client_for(self.settings().route, "app").await else { return false };
        matches!(client.head(url).send().await, Ok(r) if r.status().is_success())
    }

    /// Keeps Tor running while the result is held.
    pub fn keep_tor(&self) -> impl Drop {
        self.net.tor.lease()
    }

    pub fn interfaces(&self) -> Vec<net::Interface> {
        net::interfaces()
    }

    /// Asks a server of the Tor Project which address it sees.
    pub async fn check_route(&self, route: Route) -> Result<RouteCheck> {
        let _tor = (route == Route::Tor).then(|| self.net.tor.lease());
        let client = self.client_for(route, "check").await?;
        let v: serde_json::Value = client.get("https://check.torproject.org/api/ip").send().await?.json().await?;
        let ip = v["IP"].as_str().unwrap_or("").chars().take(64).collect();
        Ok(RouteCheck { ip, tor: v["IsTor"] == true })
    }

    /// Describes a route and tries it out. Nothing falls back to another one:
    /// a route that does not work is reported as such.
    pub async fn diagnose(&self, route: Route) -> RouteReport {
        let settings = self.settings();
        let mut r = RouteReport { route, ..RouteReport::default() };
        r.dns = match route {
            Route::Direct => "system",
            Route::Vpn => "vpn",
            Route::Proxy => "proxy",
            Route::Tor => "tor",
        }
        .into();
        match route {
            Route::Direct => r.system_proxy = settings.use_system_proxy,
            Route::Vpn => {
                if let Ok(via) = self.net.vpn() {
                    r.address = via.address.map(|a| a.to_string()).unwrap_or_default();
                    r.dns_servers = via.dns.iter().map(ToString::to_string).collect();
                    r.interface = via.name;
                }
            }
            Route::Proxy => {
                if let Ok(mut url) = url::Url::parse(settings.proxy_url.trim()) {
                    let _ = url.set_username("");
                    let _ = url.set_password(None);
                    r.proxy = url.into();
                }
            }
            Route::Tor => {}
        }
        let started = Instant::now();
        match self.check_route(route).await {
            Ok(check) => (r.ready, r.exit, r.tor) = (true, check.ip, check.tor),
            Err(e) => r.error = Some(Failure { code: e.code().into(), message: e.to_string() }),
        }
        r.millis = started.elapsed().as_millis() as u64;
        r
    }

    // ---- backup -----------------------------------------------------------

    /// The configuration as a file. With a password it also carries the keys
    /// and passwords, encrypted with it.
    pub fn export_backup(&self, password: &str) -> Result<String> {
        let settings = self.settings();
        let secrets = if password.is_empty() {
            None
        } else {
            let vault = self.lock().vault.clone();
            Some(backup::seal(&vault, &settings, password)?)
        };
        Ok(backup::write(&settings, &self.queues(), secrets))
    }

    pub fn preview_backup(&self, text: &str) -> Result<backup::Preview> {
        backup::preview(text, &self.settings())
    }

    /// Applies a backup. The configuration of before is kept as a file in the
    /// data folder. Keys and passwords are only taken over with their password.
    pub fn import_backup(&self, text: &str, password: &str) -> Result<()> {
        let (settings, queues) = backup::read(text, &self.settings())?;
        // A wrong password must not leave half of it applied.
        let keys = if password.is_empty() { Default::default() } else { backup::open(text, password)? };
        let folder = self.data.join("backups");
        std::fs::create_dir_all(&folder)?;
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f");
        std::fs::write(folder.join(format!("before-import-{stamp}.json")), self.export_backup("")?)?;
        self.set_settings(settings)?;
        for queue in queues {
            self.save_queue(queue);
        }
        let settings = self.settings();
        for (key, value) in keys.iter().filter(|(k, _)| backup::belongs(k, &settings)) {
            self.set_secret(key, value)?;
        }
        Ok(())
    }

    pub async fn check_news(&self, server: &NewsServer, password: Option<&str>) -> Result<()> {
        let password = match password.filter(|p| !p.is_empty()) {
            Some(p) => p.to_owned(),
            None => self.secret(&format!("news:{}", server.id)).unwrap_or_default(),
        };
        let route = self.settings().p2p_route;
        let _tor = (route == Route::Tor).then(|| self.net.tor.lease());
        usenet::check(&self.net, route, server, &password).await
    }

    // ---- components -------------------------------------------------------

    pub(crate) fn components_dir(&self) -> PathBuf {
        self.data.join("components")
    }

    pub fn components(&self) -> Vec<ComponentState> {
        let dir = self.components_dir();
        let state = |c: Component| {
            let own = c.installed(&dir);
            let external = c.id == "7zip" && !own && archive::find(&dir).is_some();
            ComponentState { component: c, installed: own || external, external }
        };
        components::COMPONENTS.map(state).to_vec()
    }

    /// Whether files can be scanned for viruses on this computer.
    pub fn has_scanner(&self) -> bool {
        scan::scanner().is_some()
    }

    pub async fn install_component(&self, id: &str) -> Result<()> {
        let component = components::find(id)?;
        let route = match self.settings().route {
            // Tor cannot be fetched through itself.
            Route::Tor if component.id == "tor" => Route::Direct,
            r => r,
        };
        let state = |received, done, error| Event::Component { id: component.id.into(), received, done, error };
        self.emit(state(0, false, None));
        if component.id == "tor" {
            self.net.tor.stop().await;
        }
        let mut last = Instant::now();
        let (report, dir) = (std::sync::Mutex::new(&mut last), self.components_dir());
        let result = async {
            let client = self.client_for(route, "component").await?;
            component
                .install(&client, &dir, |n| {
                    let mut last = report.lock().unwrap();
                    if last.elapsed() >= Duration::from_millis(150) {
                        **last = Instant::now();
                        self.emit(state(n, false, None));
                    }
                })
                .await
        }
        .await;
        let error = result.as_ref().err().map(|e| Failure { code: e.code().into(), message: e.to_string() });
        self.emit(state(component.size, true, error));
        result
    }

    pub async fn remove_component(&self, id: &str) -> Result<()> {
        let component = components::find(id)?;
        if component.id == "tor" {
            self.net.tor.stop().await;
        }
        component.remove(&self.components_dir())
    }

    // ---- cloud download services ------------------------------------------

    pub(crate) async fn provider_api(&self, account: &str) -> Result<Api> {
        let settings = self.settings();
        let account =
            settings.accounts.iter().find(|a| a.id == account).ok_or(Error::Invalid("this account no longer exists"))?;
        let key = self.secret(&format!("account:{}", account.id)).ok_or(Error::Status(401))?;
        // Accounts are tied to a person, so they follow the general route and
        // never share circuits with anything else.
        let client = self.client_for(settings.route, &format!("a{}", account.id)).await?;
        #[allow(unused_mut)]
        let mut api = Api::new(client, &account.provider, key)?;
        #[cfg(test)]
        api.redirect(self.provider_base.lock().unwrap().clone());
        Ok(api)
    }

    /// The account that can open the link of `item`, if there is one.
    pub(crate) async fn unlocking_account(&self, item: &Item) -> Option<String> {
        if let Some(account) = &item.account {
            return Some(account.clone());
        }
        let url = http::parse_url(&item.url).ok()?;
        let host = url.host_str()?.trim_start_matches("www.").to_owned();
        for account in self.settings().accounts.iter().filter(|a| a.links) {
            // The address itself only goes to a provider that supports it.
            let hosts = self.hosts_of(&account.id).await;
            if hosts.iter().any(|h| host == *h || host.strip_suffix(h.as_str()).is_some_and(|r| r.ends_with('.'))) {
                return Some(account.id.clone());
            }
        }
        None
    }

    async fn hosts_of(&self, account: &str) -> Arc<Vec<String>> {
        let cached = self.hosts.lock().unwrap().get(account).cloned();
        if let Some((_, list)) = cached.as_ref().filter(|(at, _)| at.elapsed() < HOSTS_VALID) {
            return list.clone();
        }
        let ask = async { self.provider_api(account).await?.hosts().await };
        match tokio::time::timeout(Duration::from_secs(15), ask).await {
            Ok(Ok(list)) => {
                let list = Arc::new(list);
                self.hosts.lock().unwrap().insert(account.into(), (Instant::now(), list.clone()));
                list
            }
            // An old list is better than none.
            _ => cached.map(|(_, l)| l).unwrap_or_default(),
        }
    }

    pub async fn account_info(&self, account: &str) -> Result<AccountInfo> {
        self.provider_api(account).await?.account().await
    }

    pub async fn library(&self, account: &str) -> Result<Vec<Remote>> {
        self.provider_api(account).await?.library().await
    }

    /// Downloads an entry of the library, or only some of its files.
    pub async fn fetch_from_library(
        &self,
        account: &str,
        id: &str,
        files: Option<Vec<usize>>,
        new: crate::NewDownload,
    ) -> Result<Vec<Id>> {
        let mut remote = self.provider_api(account).await?.status(id).await?;
        if !remote.ready {
            return Err(Error::Invalid("the provider has not finished this download yet"));
        }
        if let Some(files) = files {
            let mut n = 0;
            remote.files.retain(|_| {
                n += 1;
                files.contains(&(n - 1))
            });
        }
        let dir = new.dir.filter(|d| d.is_absolute());
        let like = Item {
            auto_dir: dir.is_none(),
            dir: dir.unwrap_or_default(),
            file_name: remote.name.clone(),
            queue: new.queue.unwrap_or_else(|| MAIN_QUEUE.into()),
            route: new.route,
            upload: new.upload,
            incognito: new.incognito,
            ..Item::default()
        };
        self.fetch_remote(&like, account, &remote)
    }

    pub async fn delete_from_library(&self, account: &str, id: &str) -> Result<()> {
        self.provider_api(account).await?.delete(id).await
    }

    pub async fn airlock(&self, account: &str, id: &str) -> Result<()> {
        self.provider_api(account).await?.airlock(id).await
    }

    pub async fn remote_files(&self, account: &str, id: &str) -> Result<Vec<RemoteFile>> {
        Ok(self.provider_api(account).await?.status(id).await?.files)
    }

    /// Name, tags and permanent storage of an entry.
    pub async fn edit_library(
        &self,
        account: &str,
        id: &str,
        name: Option<&str>,
        tags: Option<&[String]>,
        airlocked: Option<bool>,
    ) -> Result<()> {
        self.provider_api(account).await?.edit(id, name, tags, airlocked).await
    }

    pub async fn control_library(&self, account: &str, id: &str, operation: &str) -> Result<()> {
        self.provider_api(account).await?.control(id, operation).await
    }

    pub async fn remote_magnet(&self, account: &str, id: &str) -> Result<String> {
        self.provider_api(account).await?.magnet(id).await
    }

    /// Temporary direct address of a file, for other programs.
    pub async fn remote_link(&self, account: &str, reference: &str) -> Result<String> {
        Ok(self.provider_api(account).await?.link(reference).await?.url.into())
    }

    /// Whether an account has a torrent at once.
    pub async fn is_cached(&self, account: &str, url: &str, source: Option<&str>) -> Result<bool> {
        let hash = match source {
            Some(s) => {
                let bytes = STANDARD.decode(s).map_err(|_| Error::Invalid("this is not a valid torrent or NZB file"))?;
                torrent::Torrent::parse(&bytes)?.hash
            }
            None => torrent::info_hash(url)?,
        };
        self.provider_api(account).await?.cached(&hash).await
    }

    /// Asks every account that could take a download whether it has it, in the
    /// user's order and without handing anything over.
    pub async fn availability(&self, url: &str, source: Option<&str>) -> Result<Vec<Availability>> {
        let (order, kind) = match source {
            Some(s) => {
                let bytes = STANDARD.decode(s).map_err(|_| Error::Invalid("this is not a valid torrent or NZB file"))?;
                let kind = torrent::inspect(&bytes).ok_or(Error::Invalid("this is not a valid torrent or NZB file"))?;
                let item = if kind == SourceKind::Torrent { Kind::Torrent } else { Kind::Usenet };
                (Order::File(kind, String::new(), bytes), item)
            }
            None if url.starts_with("magnet:") => (Order::Magnet(url.into()), Kind::Torrent),
            None => (Order::Link(http::parse_url(url)?.into()), Kind::Http),
        };
        // Which sources may go to a provider depends on the same consent.
        if kind.is_p2p() && !self.settings().consented() {
            return Err(Error::Consent);
        }
        let mut out = Vec::new();
        for account in self.settings().accounts {
            let provider = providers::provider(&account.provider)?;
            if !provider.takes(kind, false, false) {
                continue;
            }
            let ask = async { self.provider_api(&account.id).await?.availability(&order).await };
            let (state, problem) = match if provider.cache { ask.await } else { Ok(CacheState::Unknown) } {
                Ok(state) => (state, None),
                Err(e) => (CacheState::Unknown, Some(Failure { code: e.code().into(), message: e.to_string() })),
            };
            out.push(Availability { account: account.id.clone(), state, problem });
        }
        Ok(out)
    }

    /// The first account in the user's order that has the order cached, or
    /// simply the first one if that is not required.
    pub(crate) async fn pick_account(
        &self,
        order: &Order,
        kind: Kind,
        keep: bool,
        airlock: bool,
        cached_only: bool,
    ) -> Result<String> {
        let accounts = self.settings().accounts;
        let fitting: Vec<_> = accounts
            .iter()
            .filter_map(|a| Some((a, providers::provider(&a.provider).ok()?)))
            .filter(|(_, p)| p.takes(kind, keep, airlock))
            .collect();
        let mut missing = false;
        for (account, _) in fitting.iter().filter(|(_, p)| p.cache) {
            // One service that does not answer must not stop the others.
            let Ok(api) = self.provider_api(&account.id).await else { continue };
            match api.availability(order).await {
                Ok(CacheState::Cached) => return Ok(account.id.clone()),
                Ok(CacheState::Missing) => missing = true,
                _ => {}
            }
        }
        match fitting.first() {
            Some((account, _)) if !cached_only => Ok(account.id.clone()),
            Some(_) if missing => Err(Error::Uncached),
            Some(_) => Err(Error::CacheUnknown),
            None => Err(Error::Invalid("no account can take this")),
        }
    }

    pub async fn feeds(&self, account: &str) -> Result<Vec<Feed>> {
        self.provider_api(account).await?.feeds().await
    }

    pub async fn add_feed(&self, account: &str, feed: &Feed) -> Result<()> {
        self.provider_api(account).await?.add_feed(feed).await
    }

    pub async fn control_feed(&self, account: &str, id: &str, operation: &str) -> Result<()> {
        self.provider_api(account).await?.control_feed(id, operation).await
    }

    /// Opens a file in the cloud for a player.
    pub async fn stream(&self, account: &str, reference: &str, wish: StreamWish) -> Result<StreamInfo> {
        let api = self.provider_api(account).await?;
        let mut wish = wish;
        let found = match api.play(reference, &wish).await {
            // Converting needs certain plans and does not work for every file.
            Err(_) if !wish.original => {
                wish.original = true;
                api.play(reference, &wish).await?
            }
            other => other?,
        };
        let route = self.settings().route;
        let client = self.client_for(route, "stream").await?;
        stream::reachable(&client, &found.url).await?;
        let playlist = found.url.path().ends_with(".m3u8");
        let streams = self.streams.get_or_try_init(stream::Streams::start).await?;
        Ok(StreamInfo {
            url: streams.open(stream::Kind::Web(client, found.url)),
            playlist,
            original: wish.original,
            audios: found.audios,
            subtitles: found.subtitles,
        })
    }

    /// Updates yt-dlp on request and returns the version it has then.
    pub async fn update_video_tool(&self) -> Result<String> {
        let settings = self.settings();
        let _tor = (settings.route == Route::Tor).then(|| self.keep_tor());
        crate::video::update(&self.components_dir(), &self.net, settings.route, &settings).await
    }

    /// Free and total bytes of the drive downloads go to.
    pub fn disk_space(&self) -> Option<(u64, u64)> {
        crate::power::disk_space(&self.settings().download_dir)
    }

    // ---- search -------------------------------------------------------------

    async fn indexer(&self, id: &str) -> Result<(search::Clients, Indexer, String)> {
        let settings = self.settings();
        if !settings.consented() {
            return Err(Error::Consent);
        }
        let i = settings.indexers.into_iter().find(|i| i.id == id).ok_or(Error::NotFound)?;
        let direct = reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).build()?;
        // Without the chosen route only sources at home can be asked.
        let routed = self.client_for(settings.p2p_route, "search").await.ok();
        let key = self.secret(&format!("indexer:{id}")).unwrap_or_default();
        Ok((search::Clients { direct, routed, agent: settings.user_agent }, i, key))
    }

    /// Asks one source. Nothing about the search is stored.
    pub async fn search(&self, indexer: &str, query: &str, topic: search::Topic) -> Result<Vec<search::Release>> {
        let query = query.trim();
        if query.is_empty() || query.len() > 300 {
            return Err(Error::Invalid("the search term is empty or too long"));
        }
        let (clients, i, key) = self.indexer(indexer).await?;
        let _tor = (self.settings().p2p_route == Route::Tor).then(|| self.keep_tor());
        let mut found = search::search(&clients, &i, &key, query, topic).await?;
        let mut kept = self.found.lock().unwrap();
        for r in &mut found {
            let id = kept.last().map_or(1, |k| k.0 + 1);
            kept.push((id, std::mem::replace(&mut r.link, id.to_string())));
        }
        // The results of the last few searches stay usable.
        let old = kept.len().saturating_sub(5000);
        kept.drain(..old);
        Ok(found)
    }

    pub async fn test_indexer(&self, indexer: &str) -> Result<Vec<String>> {
        let (clients, i, key) = self.indexer(indexer).await?;
        search::test(&clients, &i, &key).await
    }

    /// Loads the torrent or NZB of a result, ready to be added.
    pub async fn grab(&self, indexer: &str, release: &search::Release) -> Result<crate::NewDownload> {
        let id: u64 = release.link.parse().map_err(|_| Error::NotFound)?;
        let link = self.found.lock().unwrap().iter().find(|f| f.0 == id).map(|f| f.1.clone()).ok_or(Error::NotFound)?;
        let (clients, _, _) = self.indexer(indexer).await?;
        let mut new = crate::NewDownload { site: release.page.clone(), ..Default::default() };
        match clients.load(&link).await? {
            search::Loaded::Magnet(m) => new.url = m,
            search::Loaded::File(bytes) => {
                torrent::inspect(&bytes).ok_or(Error::Provider("the source did not deliver a torrent or NZB file".into()))?;
                new.source = Some(STANDARD.encode(bytes));
                new.file_name = Some(crate::file::sanitize(&release.title));
            }
        }
        Ok(new)
    }

    // ---- VirusTotal --------------------------------------------------------

    /// Nothing without a key or with this turned off.
    pub(crate) async fn checker(&self, route: Route) -> Option<Checker> {
        let mode = self.settings().reputation;
        let key = self.secret("service:virustotal").filter(|_| mode != Reputation::Off)?;
        let http = self.client_for(route, "reputation").await.ok()?;
        Some(Checker { http, key, upload: mode == Reputation::Upload, base: None })
    }

    pub async fn check_reputation_key(&self) -> Result<()> {
        let key = self.secret("service:virustotal").ok_or(Error::Status(401))?;
        let http = self.client_for(self.settings().route, "reputation").await?;
        Checker { http, key, upload: false, base: None }.test().await
    }

    pub async fn start_sign_in(&self, provider: &str) -> Result<SignIn> {
        if !providers::provider(provider)?.sign_in {
            return Err(Error::Invalid("this provider does not support that"));
        }
        let client = self.client_for(self.settings().route, "signin").await?;
        Api::new(client, provider, String::new())?.sign_in().await
    }

    /// Stores the key once the user has confirmed the code in the browser.
    pub async fn finish_sign_in(&self, provider: &str, account: &str, device_code: &str) -> Result<bool> {
        let client = self.client_for(self.settings().route, "signin").await?;
        let key = Api::new(client, provider, String::new())?.finish_sign_in(device_code).await?;
        if let Some(key) = &key {
            self.set_secret(&format!("account:{account}"), key)?;
        }
        Ok(key.is_some())
    }

    // ---- cloud storage ----------------------------------------------------

    pub(crate) fn storage_tools(&self, route: Route) -> Tools {
        let mut i = self.lock();
        if !i.vault.contains_key(storage::CONFIG_KEY) {
            i.vault.insert(storage::CONFIG_KEY.into(), crate::random_hex(32));
            i.dirty = true;
        }
        Tools {
            components: self.components_dir(),
            config: self.data.join("rclone.conf"),
            net: self.net.clone(),
            route,
            vault: i.vault.clone(),
        }
    }

    fn storage_for(&self, destination: &str) -> Result<(Tools, Destination)> {
        let settings = self.settings();
        let d = settings.destinations.into_iter().find(|d| d.id == destination).ok_or(Error::NotFound)?;
        Ok((self.storage_tools(settings.route), d))
    }

    /// Signs in through the browser; the user has five minutes for it.
    pub async fn sign_in_storage(&self, destination: &str) -> Result<()> {
        let (tools, d) = self.storage_for(destination)?;
        let limit = Duration::from_secs(300);
        // The app opens the page and offers it in case that does not work.
        let show = |url: &str| self.emit(Event::SignInPage(url.into()));
        tokio::time::timeout(limit, tools.sign_in(&d, show)).await.map_err(|_| Error::Network("nobody signed in".into()))?
    }

    pub async fn check_storage(&self, destination: &str) -> Result<()> {
        let (tools, d) = self.storage_for(destination)?;
        tools.check(&d).await
    }

    pub async fn forget_storage(&self, destination: &str) -> Result<()> {
        let (tools, d) = self.storage_for(destination)?;
        tools.forget(&d).await
    }
}
