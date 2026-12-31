//! Cloud services that download on the user's behalf.
//!
//! All of them follow the same pattern: hand something over, wait until the
//! service has it, then ask for direct links. The differences are in `apis`.

mod apis;
#[cfg(test)]
mod tests;

use crate::{
    job::Ctx,
    model::{FileEntry, Item, Kind, SourceKind, Stage},
    Error, Result,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{sync::atomic::Ordering::Relaxed, time::Duration};
use url::Url;

/// What a service can do.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    /// Where the user finds the API key.
    pub key_url: &'static str,
    pub torrents: bool,
    pub usenet: bool,
    /// Turns links of file hosts into direct ones.
    pub links: bool,
    /// Can fetch ordinary web addresses into the cloud.
    pub web: bool,
    /// Has a list of finished downloads.
    pub library: bool,
    /// Permanent storage.
    pub airlock: bool,
    /// Sign in through the browser instead of copying a key.
    pub sign_in: bool,
    /// Names, tags, a queue, feeds and exports.
    pub manage: bool,
    /// Can say whether it has something without being asked to load it.
    pub cache: bool,
}

impl Provider {
    /// Whether it can take over this kind of download.
    pub fn takes(&self, kind: Kind, keep: bool, airlock: bool) -> bool {
        let fits = match kind {
            Kind::Torrent => self.torrents,
            Kind::Usenet => self.usenet,
            Kind::Remote => self.torrents || self.usenet || self.web,
            _ if keep => self.web,
            _ => self.links || self.web,
        };
        fits && (!airlock || self.airlock) && (!keep || self.library || self.web)
    }
}

const NONE: Provider = Provider {
    id: "",
    name: "",
    key_url: "",
    torrents: true,
    usenet: false,
    links: true,
    web: false,
    library: true,
    airlock: false,
    sign_in: false,
    manage: false,
    cache: false,
};

pub const PROVIDERS: [Provider; 9] = [
    Provider {
        id: "torbox",
        name: "TorBox",
        key_url: "https://torbox.app/settings",
        usenet: true,
        web: true,
        links: false,
        airlock: true,
        sign_in: true,
        manage: true,
        cache: true,
        ..NONE
    },
    Provider { id: "realdebrid", name: "Real-Debrid", key_url: "https://real-debrid.com/apitoken", ..NONE },
    Provider { id: "alldebrid", name: "AllDebrid", key_url: "https://alldebrid.com/apikeys", ..NONE },
    Provider {
        id: "premiumize",
        name: "Premiumize.me",
        key_url: "https://www.premiumize.me/account",
        usenet: true,
        web: true,
        cache: true,
        ..NONE
    },
    Provider { id: "debridlink", name: "Debrid-Link", key_url: "https://debrid-link.com/webapp/apikey", ..NONE },
    Provider {
        id: "offcloud",
        name: "Offcloud",
        key_url: "https://offcloud.com/#/account",
        web: true,
        library: false,
        cache: true,
        ..NONE
    },
    Provider { id: "deepbrid", name: "Deepbrid", key_url: "https://www.deepbrid.com/api-docs", ..NONE },
    Provider { id: "putio", name: "put.io", key_url: "https://app.put.io/oauth", links: false, web: true, ..NONE },
    Provider {
        id: "onefichier",
        name: "1fichier",
        key_url: "https://1fichier.com/console/params.pl",
        torrents: false,
        library: false,
        ..NONE
    },
];

pub fn provider(id: &str) -> Result<&'static Provider> {
    PROVIDERS.iter().find(|p| p.id == id).ok_or(Error::Invalid("unknown provider"))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AccountInfo {
    pub user: String,
    pub plan: String,
    /// Unix seconds or an ISO date, as the service puts it.
    pub expires: String,
    /// Bytes loaded there so far and what is in permanent storage.
    pub downloaded: u64,
    pub airlocked: u64,
}

/// Whether a service has something in its cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CacheState {
    Cached,
    Missing,
    /// It offers no way to ask, or not for this.
    #[default]
    Unknown,
}

/// The accounts that can be asked for a download, with what they answered.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Availability {
    pub account: String,
    pub state: CacheState,
    /// Why the service could not be asked.
    pub problem: Option<crate::Failure>,
}

/// Stands for the first account, in the user's order, that has it cached.
pub const AUTO_ACCOUNT: &str = "auto";

/// Something handed over to a service.
pub enum Order {
    Magnet(String),
    File(SourceKind, String, Vec<u8>),
    Link(String),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RemoteFile {
    pub path: String,
    pub size: u64,
    pub reference: String,
}

/// An entry in the cloud.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Remote {
    pub id: String,
    pub name: String,
    pub size: u64,
    /// 0 to 1.
    pub progress: f64,
    pub speed: u64,
    pub ready: bool,
    pub failed: bool,
    pub airlocked: bool,
    /// Waits for a free place at the service.
    pub queued: bool,
    pub tags: Vec<String>,
    /// What the service says about it.
    pub state: String,
    pub files: Vec<RemoteFile>,
}

/// A feed the service watches.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Feed {
    pub id: String,
    pub name: String,
    pub url: String,
    pub kind: String,
    pub minutes: u64,
    pub paused: bool,
}

/// How to play a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Playable {
    pub url: Url,
    pub audios: Vec<String>,
    pub subtitles: Vec<String>,
}

/// Direct address of a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Direct {
    pub url: Url,
    pub name: Option<String>,
}

/// Sign-in in the browser with a short code.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SignIn {
    pub device_code: String,
    pub code: String,
    pub url: String,
    pub interval: u64,
}

pub struct Api {
    http: reqwest::Client,
    provider: &'static Provider,
    key: String,
    /// Replaces the scheme and host in tests.
    base: Option<String>,
}

#[cfg(test)]
impl Api {
    pub fn redirect(&mut self, base: Option<String>) {
        self.base = base;
    }
}

enum Body {
    None,
    Form(Vec<(&'static str, String)>),
    Json(Value),
    /// Fields and one file.
    Upload(Vec<(&'static str, String)>, &'static str, String, Vec<u8>),
    Raw(Vec<u8>),
}

impl Api {
    pub fn new(http: reqwest::Client, provider_id: &str, key: String) -> Result<Self> {
        Ok(Self { http, provider: provider(provider_id)?, key, base: None })
    }

    /// Sends a request and returns the answer. `auth` is the scheme for the
    /// `Authorization` header.
    async fn call(&self, method: &str, url: &str, auth: Option<&str>, body: Body) -> Result<Value> {
        let url = match &self.base {
            Some(base) => format!("{base}/{}", url.splitn(4, '/').nth(3).unwrap_or("")),
            None => url.to_owned(),
        };
        let method = reqwest::Method::from_bytes(method.as_bytes()).map_err(|_| Error::InvalidUrl)?;
        let mut req = self.http.request(method, url).timeout(Duration::from_secs(60)).header("Accept", "application/json");
        if let Some(scheme) = auth {
            // Marked as sensitive, so it never shows up in debug output.
            let mut value = reqwest::header::HeaderValue::from_str(&format!("{scheme} {}", self.key.trim()))
                .map_err(|_| Error::Invalid("the API key contains invalid characters"))?;
            value.set_sensitive(true);
            req = req.header("Authorization", value);
        }
        req = match body {
            Body::None => req,
            Body::Form(fields) => req.form(&fields),
            Body::Json(v) => req.json(&v),
            Body::Raw(b) => req.body(b),
            Body::Upload(fields, name, file, data) => {
                let part = reqwest::multipart::Part::bytes(data).file_name(file);
                let form = fields.into_iter().fold(reqwest::multipart::Form::new(), |f, (k, v)| f.text(k, v));
                req.multipart(form.part(name, part))
            }
        };
        let resp = req.send().await?;
        let status = resp.status();
        let text = resp.bytes().await?;
        if text.len() > 32 << 20 {
            return Err(Error::Provider("the answer is too large".into()));
        }
        let value: Value = serde_json::from_slice(&text).unwrap_or(Value::Null);
        if let Some(message) = failure(&value) {
            // Too many requests or a server problem will pass.
            return Err(match status.as_u16() {
                code @ (429 | 500..=599) => Error::Status(code),
                401 => Error::Status(401),
                _ => Error::Provider(format!("{}: {message}", self.provider.name)),
            });
        }
        if !status.is_success() {
            return Err(Error::Status(status.as_u16()));
        }
        Ok(value)
    }
}

/// Finds the error message in the formats the services use.
fn failure(v: &Value) -> Option<String> {
    let text = |v: Option<&Value>| v.and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
    let flagged = v["success"] == false
        || v["status"] == "error"
        || v["status"] == "KO"
        || v["status"] == "ERROR"
        || v["error"].as_i64().is_some_and(|e| e != 0)
        || (v["success"] != true && (v["error"].is_string() || v["not_available"].is_string()));
    if !flagged {
        return None;
    }
    let message = text(v.pointer("/error/message"))
        .or(text(v.get("detail")))
        .or(text(v.get("message")))
        .or(text(v.get("error_message")))
        .or(text(v.get("error_description")))
        .or(text(v.get("error")))
        .or(text(v.get("not_available")).map(|n| format!("not available ({n})")))
        .unwrap_or_else(|| "the request was refused".into());
    Some(message.chars().filter(|c| !c.is_control()).take(300).collect())
}

/// Runs a [`crate::Kind::Remote`] item.
pub async fn run(ctx: &Ctx, item: &Item) -> Result<()> {
    ctx.live.set_stage(Stage::Cloud);
    let engine = ctx.engine()?;
    let mut account = item.account.clone().ok_or(Error::Invalid("no account is selected"))?;
    let (api, id) = match &item.remote_id {
        Some(id) => (engine.provider_api(&account).await?, id.clone()),
        None => {
            let source = [(SourceKind::Torrent, "torrent"), (SourceKind::Nzb, "nzb")]
                .into_iter()
                .find_map(|(kind, ext)| Some((kind, std::fs::read(ctx.source_path(item.id, ext)).ok()?)));
            let order = || match &source {
                Some((kind, data)) => Order::File(*kind, item.file_name.clone(), data.clone()),
                None if item.url.starts_with("magnet:") => Order::Magnet(item.url.clone()),
                None => Order::Link(item.url.clone()),
            };
            let settings = engine.settings();
            let cached_only = item.cached_only.unwrap_or(settings.cached_only);
            if account == AUTO_ACCOUNT {
                // What is left at the provider or moved to permanent storage
                // limits the choice.
                let kind = match item.kind {
                    Kind::Remote if item.url.starts_with("magnet:") => Kind::Torrent,
                    Kind::Remote if item.url.starts_with("nzb:") => Kind::Usenet,
                    Kind::Remote => Kind::Http,
                    other => other,
                };
                account = ctx.cancellable(engine.pick_account(&order(), kind, item.keep, item.airlock, cached_only)).await??;
                let chosen = account.clone();
                engine.update_item(item.id, |i| i.account = Some(chosen));
            }
            let api = engine.provider_api(&account).await?;
            // Without a certain "yes" nothing is handed over.
            if cached_only {
                match ctx.cancellable(api.availability(&order())).await?? {
                    CacheState::Cached => {}
                    CacheState::Missing => return Err(Error::Uncached),
                    CacheState::Unknown => return Err(Error::CacheUnknown),
                }
            }
            // Not repeated on errors: the service may have taken the order.
            let seed = settings.torrent.seed.mode;
            let id = ctx.cancellable(api.submit(order(), &item.secrets.password, seed, cached_only)).await??;
            engine.update_item(item.id, |i| i.remote_id = Some(id.clone()));
            (api, id)
        }
    };

    let mut wait = 2;
    let remote = loop {
        let r = ctx.retry(|| api.status(&id)).await?;
        if r.failed {
            // Starting again needs a new order.
            engine.update_item(item.id, |i| i.remote_id = None);
            return Err(Error::Provider(format!("{}: the download failed there", api.provider.name)));
        }
        ctx.live.written.store((r.size as f64 * r.progress.clamp(0.0, 1.0)) as u64, Relaxed);
        ctx.live.estimate.store(r.size, Relaxed);
        ctx.live.remote_speed.store(r.speed, Relaxed);
        engine.update_item(item.id, |i| {
            if !r.name.is_empty() && i.auto_name {
                i.file_name = crate::file::sanitize(&r.name);
            }
            i.total = Some(r.size).filter(|&s| s > 0);
        });
        if r.ready {
            break r;
        }
        ctx.cancellable(tokio::time::sleep(Duration::from_secs(wait))).await?;
        // Fast at first for what is cached, then easy on the service.
        wait = (wait + 1).min(12);
    };
    if item.airlock {
        ctx.retry(|| api.airlock(&id)).await?;
    }
    if !item.keep {
        if remote.files.is_empty() {
            return Err(Error::Provider(format!("{}: there are no files", api.provider.name)));
        }
        engine.fetch_remote(item, &account, &remote)?;
    }
    Ok(())
}

impl Remote {
    pub fn entries(&self) -> Vec<FileEntry> {
        let list = self.files.iter().map(|f| FileEntry {
            path: crate::bundle::safe_path(f.path.split(['/', '\\']).filter(|p| !p.is_empty())),
            size: f.size,
            done: 0,
            selected: true,
        });
        let mut list: Vec<FileEntry> = list.collect();
        crate::bundle::unique_paths(&mut list);
        list
    }
}
