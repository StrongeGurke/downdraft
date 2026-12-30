//! Saves and restores the configuration. Keys and passwords are never part of
//! it: they are bound to this Windows account and stay where they are.

use crate::{
    model::{self, Queue, Settings},
    Error, Result,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const FORMAT: &str = "downdraft-backup";
const VERSION: u32 = 1;

#[derive(Serialize)]
struct Out<'a> {
    format: &'a str,
    version: u32,
    settings: &'a Settings,
    queues: &'a [Queue],
}

/// What a backup file would bring.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preview {
    pub queues: u32,
    pub accounts: u32,
    pub servers: u32,
    pub indexers: u32,
    pub categories: u32,
    pub presets: u32,
    /// Names of the settings that would get another value.
    pub changes: Vec<String>,
}

pub fn write(settings: &Settings, queues: &[Queue]) -> String {
    let mut settings = settings.clone();
    // Can contain a password, and consent is given per computer.
    settings.proxy_url.clear();
    settings.consent = Default::default();
    serde_json::to_string_pretty(&Out { format: FORMAT, version: VERSION, settings: &settings, queues }).unwrap_or_default()
}

/// Reads a file and fits it to this computer: what it cannot bring stays as
/// it is, and accounts, servers and folders that exist here are not removed.
pub fn read(text: &str, now: &Settings) -> Result<(Settings, Vec<Queue>)> {
    let bad = Error::Invalid("this is not a Downdraft backup");
    let mut doc: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| bad)?;
    if doc["format"] != FORMAT || !doc["settings"].is_object() {
        return Err(Error::Invalid("this is not a Downdraft backup"));
    }
    if doc["version"].as_u64().is_none_or(|v| v > VERSION.into()) {
        return Err(Error::Invalid("this backup is from a newer version of Downdraft"));
    }
    model::migrate(&mut doc["settings"]);
    let invalid = |_| Error::Invalid("the backup is damaged");
    let mut s: Settings = serde_json::from_value(doc["settings"].take()).map_err(invalid)?;
    let queues: Vec<Queue> = match doc["queues"].take() {
        Value::Null => Vec::new(),
        v => serde_json::from_value(v).map_err(invalid)?,
    };
    s.proxy_url = now.proxy_url.clone();
    s.consent = now.consent.clone();
    if !s.download_dir.is_absolute() || !s.download_dir.ancestors().last().is_some_and(|root| root.exists()) {
        s.download_dir = now.download_dir.clone();
    }
    // Removing one of these would also throw away its key.
    keep(&mut s.accounts, &now.accounts, |a| &a.id);
    keep(&mut s.usenet.servers, &now.usenet.servers, |a| &a.id);
    keep(&mut s.indexers, &now.indexers, |a| &a.id);
    keep(&mut s.destinations, &now.destinations, |a| &a.id);
    Ok((s, queues))
}

fn keep<T: Clone>(new: &mut Vec<T>, old: &[T], id: impl Fn(&T) -> &String) {
    let missing: Vec<T> = old.iter().filter(|o| !new.iter().any(|n| id(n) == id(o))).cloned().collect();
    new.extend(missing);
}

pub fn preview(text: &str, now: &Settings) -> Result<Preview> {
    let (new, queues) = read(text, now)?;
    let fields = |s: &Settings| serde_json::to_value(s).unwrap_or_default();
    let (a, b) = (fields(now), fields(&new));
    let mut changes: Vec<String> = b
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, v)| *k != "version" && a.get(k.as_str()) != Some(v))
        .map(|(k, _)| k.clone())
        .collect();
    changes.sort();
    let count = |n: usize| n.min(u32::MAX as usize) as u32;
    Ok(Preview {
        queues: count(queues.len()),
        accounts: count(new.accounts.len()),
        servers: count(new.usenet.servers.len()),
        indexers: count(new.indexers.len()),
        categories: count(new.categories.len()),
        presets: count(new.presets.len()),
        changes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Account;

    fn settings() -> Settings {
        let mut s = Settings { download_dir: std::env::temp_dir(), ..Settings::default() };
        s.proxy_url = "socks5://me:hunter2@p.example".into();
        s.accounts.push(Account { id: "here".into(), provider: "torbox".into(), ..Account::default() });
        s
    }

    #[test]
    fn carries_no_secrets_and_removes_nothing() {
        let now = settings();
        let mut other = Settings { download_dir: "relative".into(), max_active: 9, ..Settings::default() };
        other.accounts.push(Account { id: "there".into(), provider: "putio".into(), ..Account::default() });
        let text = write(&other, &[Queue::default()]);
        assert!(!write(&now, &[]).contains("hunter2"));
        let (s, queues) = read(&text, &now).unwrap();
        assert_eq!(s.accounts.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["there", "here"]);
        assert_eq!(
            (s.max_active, s.proxy_url.clone(), s.download_dir.clone(), queues.len()),
            (9, now.proxy_url.clone(), now.download_dir.clone(), 1)
        );
        let p = preview(&text, &now).unwrap();
        assert!(p.changes.contains(&"maxActive".to_owned()) && !p.changes.contains(&"downloadDir".to_owned()), "{p:?}");
    }

    #[test]
    fn refuses_foreign_and_newer_files() {
        let now = settings();
        for bad in ["", "{}", "[1]", r#"{"format":"downdraft-backup","version":99,"settings":{}}"#] {
            assert!(read(bad, &now).is_err(), "{bad}");
        }
    }
}
