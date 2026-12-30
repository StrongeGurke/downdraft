//! Prowlarr through its own interface: one entry stands for all indexers that
//! are set up there, with everything Prowlarr can do for them.

use super::{Clients, Release, Topic};
use crate::{Error, Result};
use serde_json::Value;
use url::Url;

const KEY: &str = "X-Api-Key";

fn address(base: &Url, path: &str) -> Result<Url> {
    // It may live in a subfolder of a server.
    let mut base = base.clone();
    base.set_query(None);
    let folder = base.path().trim_end_matches('/').to_owned();
    base.set_path(&format!("{folder}/api/v1/{path}"));
    Ok(base)
}

async fn ask(clients: &Clients, url: &Url, key: &str) -> Result<Vec<Value>> {
    let bytes = clients.text(url, Some((KEY, key))).await?;
    match serde_json::from_slice(&bytes) {
        Ok(Value::Array(list)) => Ok(list),
        _ => Err(Error::Provider("this address does not belong to Prowlarr".into())),
    }
}

pub async fn indexers(clients: &Clients, base: &Url, key: &str) -> Result<Vec<String>> {
    let list = ask(clients, &address(base, "indexer")?, key).await?;
    let on = |v: &&Value| v["enable"] != false;
    Ok(list.iter().filter(on).filter_map(|v| v["name"].as_str()).map(|n| n.chars().take(60).collect()).collect())
}

pub async fn search(clients: &Clients, base: &Url, key: &str, query: &str, topic: Topic) -> Result<Vec<Release>> {
    let mut url = address(base, "search")?;
    url.query_pairs_mut().append_pair("query", query).append_pair("type", "search").append_pair("limit", "300");
    if let Some(n) = topic.number() {
        url.query_pairs_mut().append_pair("categories", &n.to_string());
    }
    Ok(ask(clients, &url, key).await?.iter().map(release).collect())
}

fn release(v: &Value) -> Release {
    let text = |k: &str| v[k].as_str().unwrap_or("").to_owned();
    let number = |k: &str| v[k].as_u64().and_then(|n| u32::try_from(n).ok());
    let magnet = [text("magnetUrl"), text("guid")].into_iter().find(|u| u.starts_with("magnet:"));
    Release {
        title: text("title"),
        size: v["size"].as_u64().filter(|&s| s > 0),
        seeders: number("seeders"),
        leechers: number("leechers"),
        grabs: number("grabs"),
        published: text("publishDate").chars().take(10).collect(),
        usenet: v["protocol"] == "usenet",
        link: Some(text("downloadUrl")).filter(|u| !u.is_empty()).or(magnet).unwrap_or_default(),
        page: text("infoUrl"),
        source: text("indexer"),
    }
}
