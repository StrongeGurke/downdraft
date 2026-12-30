//! Search over sources the user has added. None are built in.
//!
//! Prowlarr answers for everything that is set up there. Jackett, NZBHydra and
//! many Usenet indexers speak Torznab or Newznab, and any other site or feed
//! can be described with a few selectors.

mod feed;
mod prowlarr;
mod web;

use crate::{
    model::{Indexer, IndexerKind},
    Error, Result,
};
use reqwest::{Client, Response};
use serde::{Deserialize, Serialize};
use std::{net::IpAddr, time::Duration};
use url::Url;

pub use web::check as check_rules;

const MAX_ANSWER: usize = 16 << 20;
const MAX_RESULTS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Topic {
    #[default]
    All,
    Movies,
    Tv,
    Audio,
    Books,
    Software,
}

impl Topic {
    /// Category numbers all these programs agree on.
    fn number(self) -> Option<u32> {
        match self {
            Topic::All => None,
            Topic::Movies => Some(2000),
            Topic::Audio => Some(3000),
            Topic::Software => Some(4000),
            Topic::Tv => Some(5000),
            Topic::Books => Some(7000),
        }
    }
}

/// Something that was found.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Release {
    pub title: String,
    pub size: Option<u64>,
    pub seeders: Option<u32>,
    pub leechers: Option<u32>,
    pub grabs: Option<u32>,
    /// As the source writes it, or an ISO date.
    pub published: String,
    pub usenet: bool,
    /// Address of the torrent, NZB or a magnet link. It can contain the key of
    /// the source, so it is replaced by a number before anyone sees it.
    pub link: String,
    /// Page with details.
    pub page: String,
    /// Where Prowlarr has it from.
    pub source: String,
}

impl Release {
    /// Nothing from outside is taken as it is.
    fn tidy(mut self) -> Option<Self> {
        let clean = |s: &str, n: usize| {
            s.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(n).collect()
        };
        self.title = clean(&self.title, 300);
        self.published = clean(&self.published, 40);
        self.source = clean(&self.source, 60);
        if !self.page.starts_with("https://") && !self.page.starts_with("http://") {
            self.page.clear();
        }
        let web = Url::parse(&self.link).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host());
        let magnet = self.link.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("magnet:?"));
        (!self.title.is_empty() && self.link.len() < 16_384 && (web || magnet)).then_some(self)
    }
}

/// On this computer or in the home network. Those are asked directly, because
/// no VPN or proxy could reach them.
pub fn is_local(url: &Url) -> bool {
    let Some(host) = url.host_str() else { return false };
    let host = host.trim_matches(['[', ']']).to_ascii_lowercase();
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(a)) => a.is_loopback() || a.is_private() || a.is_link_local(),
        Ok(IpAddr::V6(a)) => a.is_loopback() || a.is_unique_local() || a.is_unicast_link_local(),
        Err(_) => {
            !host.contains('.') || [".localhost", ".local", ".lan", ".home.arpa", ".internal"].iter().any(|e| host.ends_with(e))
        }
    }
}

/// Checks the address of a source. Keys must not travel unencrypted.
pub fn check_address(text: &str, with_key: bool) -> Result<Url> {
    let url = crate::http::parse_url(&text.replace("{query}", "q"))?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(Error::Invalid("the address must not contain a user name or password"));
    }
    if with_key && url.scheme() == "http" && !is_local(&url) {
        return Err(Error::Insecure);
    }
    Ok(url)
}

/// Clients for one search. The direct one never follows a redirect, which
/// could otherwise lead out of the home network past the VPN.
pub struct Clients {
    pub direct: Client,
    pub routed: Option<Client>,
    pub agent: String,
}

impl Clients {
    fn pick(&self, url: &Url) -> Result<&Client> {
        if is_local(url) {
            Ok(&self.direct)
        } else {
            self.routed.as_ref().ok_or(Error::Unprotected)
        }
    }

    async fn get(&self, url: &Url, key: Option<(&str, &str)>) -> Result<Response> {
        let mut req = self.pick(url)?.get(url.clone()).header("User-Agent", &self.agent).timeout(Duration::from_secs(60));
        if let Some((name, key)) = key {
            let mut v = reqwest::header::HeaderValue::from_str(key.trim())
                .map_err(|_| Error::Invalid("the API key contains invalid characters"))?;
            v.set_sensitive(true);
            req = req.header(name, v);
        }
        Ok(req.send().await?)
    }

    async fn text(&self, url: &Url, key: Option<(&str, &str)>) -> Result<Vec<u8>> {
        body(self.get(url, key).await?, MAX_ANSWER).await
    }

    /// Loads the torrent or NZB behind a link, or returns the magnet link it
    /// leads to.
    pub async fn load(&self, link: &str) -> Result<Loaded> {
        let mut link = link.to_owned();
        for _ in 0..8 {
            if link.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("magnet:")) {
                return Ok(Loaded::Magnet(link));
            }
            let url = crate::http::parse_url(&link)?;
            let r = self.get(&url, None).await?;
            if !r.status().is_redirection() {
                return body(r, 64 << 20).await.map(Loaded::File);
            }
            let to = r.headers().get("location").and_then(|v| v.to_str().ok()).unwrap_or("");
            link = url.join(to).map_err(|_| Error::InvalidUrl)?.into();
        }
        Err(Error::Invalid("the source redirects in circles"))
    }
}

pub enum Loaded {
    Magnet(String),
    File(Vec<u8>),
}

async fn body(mut r: Response, max: usize) -> Result<Vec<u8>> {
    if !r.status().is_success() {
        return Err(Error::Status(r.status().as_u16()));
    }
    let mut out = Vec::new();
    while let Some(c) = r.chunk().await? {
        out.extend_from_slice(&c);
        if out.len() > max {
            return Err(Error::Provider("the answer is too large".into()));
        }
    }
    Ok(out)
}

pub async fn search(clients: &Clients, i: &Indexer, key: &str, query: &str, topic: Topic) -> Result<Vec<Release>> {
    let base = check_address(&i.url, !key.is_empty())?;
    let found = match i.kind {
        IndexerKind::Prowlarr => prowlarr::search(clients, &base, key, query, topic).await?,
        IndexerKind::Torznab | IndexerKind::Newznab => feed::search(clients, i, base, key, query, topic).await?,
        IndexerKind::Web => web::search(clients, i, query).await?,
    };
    Ok(found.into_iter().filter_map(Release::tidy).take(MAX_RESULTS).collect())
}

/// Makes sure that a source answers and accepts the key. Returns what it
/// offers, for example the names of the indexers in Prowlarr.
pub async fn test(clients: &Clients, i: &Indexer, key: &str) -> Result<Vec<String>> {
    let base = check_address(&i.url, !key.is_empty())?;
    match i.kind {
        IndexerKind::Prowlarr => prowlarr::indexers(clients, &base, key).await,
        IndexerKind::Torznab | IndexerKind::Newznab => feed::test(clients, base, key).await.map(|()| Vec::new()),
        IndexerKind::Web => web::search(clients, i, "test").await.map(|_| Vec::new()),
    }
}

/// Reads sizes such as `1.4 GiB` or `700 MB`.
fn size(text: &str) -> Option<u64> {
    let t = text.trim().replace('\u{a0}', " ");
    let split = t.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',')).unwrap_or(t.len());
    let mut number = t[..split].to_owned();
    if number.contains('.') {
        number = number.replace(',', "");
    }
    let n: f64 = number.replace(',', ".").parse().ok()?;
    let unit = match t[split..].trim().to_ascii_lowercase().chars().next() {
        None | Some('b') => 1.0,
        Some('k') => 1024.0,
        Some('m') => 1024f64.powi(2),
        Some('g') => 1024f64.powi(3),
        Some('t') => 1024f64.powi(4),
        _ => return None,
    };
    Some((n * unit) as u64)
}

#[cfg(test)]
mod tests;
