//! What has been downloaded, apart from the current list. It stays in a local
//! file, holds no credentials and can be cleared without touching any file.

use crate::{
    model::{Item, Kind, Route, Status},
    torrent,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf, sync::Mutex};
use url::Url;

const MAX_RECORDS: usize = 5000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Record {
    pub number: u64,
    /// Milliseconds since 1970.
    pub at: i64,
    pub name: String,
    /// Without anything that looks like a credential.
    pub url: String,
    pub host: String,
    pub kind: Kind,
    pub category: String,
    pub queue: String,
    pub route: Route,
    pub tags: Vec<String>,
    pub size: u64,
    pub active_ms: u64,
    pub ok: bool,
    /// Error code of a failed download.
    pub error: String,
    pub path: PathBuf,
    /// Set if it has been verified.
    pub checksum: Option<String>,
}

/// An address that is safe to keep: signed parameters and the trackers of
/// magnet links, which can hold passkeys, are dropped.
pub fn clean_url(url: &str) -> String {
    if url.starts_with("magnet:") {
        return torrent::info_hash(url).map(|h| format!("magnet:?xt=urn:btih:{h}")).unwrap_or_default();
    }
    let Ok(mut u) = Url::parse(url) else { return String::new() };
    let _ = u.set_username("");
    let _ = u.set_password(None);
    u.set_fragment(None);
    let secret = |k: &str| {
        let k = k.to_ascii_lowercase();
        ["token", "sig", "signature", "key", "auth", "pass", "password", "session", "sid", "hmac", "policy", "secret"]
            .iter()
            .any(|s| k.ends_with(s))
    };
    if u.query_pairs().any(|(k, _)| secret(&k)) {
        u.set_query(None);
    }
    u.into()
}

impl Record {
    /// `None` for downloads that are not over or shall leave no trace.
    pub fn of(item: &Item, route: Route, now: i64) -> Option<Self> {
        let ok = item.status == Status::Completed;
        if item.incognito || !(ok || item.status == Status::Failed) {
            return None;
        }
        let url = clean_url(&item.url);
        let host = Url::parse(&url).ok().and_then(|u| u.host_str().map(str::to_owned));
        Some(Self {
            number: 0,
            at: now,
            name: item.file_name.clone(),
            host: host.unwrap_or_else(|| item.info.site.clone()),
            url,
            kind: item.kind,
            category: item.category.clone(),
            queue: item.queue.clone(),
            route,
            tags: item.tags.clone(),
            size: item.total.unwrap_or(item.downloaded),
            active_ms: item.stats.active_ms,
            ok,
            error: item.error.as_ref().map(|e| e.code.clone()).unwrap_or_default(),
            path: if ok && !item.moved { item.path() } else { PathBuf::new() },
            checksum: item.checksum.clone().filter(|_| ok),
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Total {
    pub name: String,
    pub count: u64,
    pub bytes: u64,
}

/// Figures for the overview.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Summary {
    pub completed: u64,
    pub failed: u64,
    pub bytes: u64,
    pub hosts: Vec<Total>,
    pub queues: Vec<Total>,
    pub categories: Vec<Total>,
    /// Bytes per day, oldest first, as days since 1970.
    pub days: Vec<(i64, u64)>,
}

/// Sums up everything from `since` on.
pub fn summarize(records: &[Record], since: i64) -> Summary {
    let mut out = Summary::default();
    let mut groups: [BTreeMap<&str, (u64, u64)>; 3] = Default::default();
    let mut days = BTreeMap::<i64, u64>::new();
    for r in records.iter().filter(|r| r.at >= since) {
        if !r.ok {
            out.failed += 1;
            continue;
        }
        out.completed += 1;
        out.bytes += r.size;
        *days.entry(r.at.div_euclid(86_400_000)).or_default() += r.size;
        for (group, name) in groups.iter_mut().zip([&r.host, &r.queue, &r.category]) {
            let e = group.entry(name).or_default();
            e.0 += 1;
            e.1 += r.size;
        }
    }
    let list = |g: &BTreeMap<&str, (u64, u64)>| {
        let mut list: Vec<Total> = g.iter().map(|(&name, &(count, bytes))| Total { name: name.into(), count, bytes }).collect();
        list.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
        list.truncate(20);
        list
    };
    [out.hosts, out.queues, out.categories] = [list(&groups[0]), list(&groups[1]), list(&groups[2])];
    out.days = days.into_iter().collect();
    out
}

/// Addresses and folders are left out, since exports get passed on.
pub fn export(records: &[Record], csv: bool) -> String {
    let rows = records.iter().map(|r| {
        let day = chrono::DateTime::from_timestamp_millis(r.at).map(|d| d.to_rfc3339()).unwrap_or_default();
        (day, r)
    });
    if !csv {
        let list: Vec<_> = rows
            .map(|(date, r)| {
                serde_json::json!({
                    "date": date, "name": r.name, "host": r.host, "kind": r.kind, "category": r.category,
                    "queue": r.queue, "tags": r.tags, "bytes": r.size, "seconds": r.active_ms / 1000,
                    "ok": r.ok, "error": r.error,
                })
            })
            .collect();
        return serde_json::to_string_pretty(&list).unwrap_or_default();
    }
    // A leading sign would make a spreadsheet run the cell as a formula.
    let cell = |s: &str| {
        let guard = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) { "'" } else { "" };
        format!("\"{guard}{}\"", s.replace('"', "\"\""))
    };
    let mut out = String::from("date,name,host,category,queue,tags,bytes,seconds,ok,error\r\n");
    for (date, r) in rows {
        out += &[
            date,
            cell(&r.name),
            cell(&r.host),
            cell(&r.category),
            cell(&r.queue),
            cell(&r.tags.join(" ")),
            r.size.to_string(),
            (r.active_ms / 1000).to_string(),
            r.ok.to_string(),
            cell(&r.error),
        ]
        .join(",");
        out += "\r\n";
    }
    out
}

#[derive(Debug)]
pub struct History {
    path: PathBuf,
    records: Mutex<Vec<Record>>,
}

impl History {
    pub fn load(path: PathBuf) -> Self {
        let records = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { path, records: Mutex::new(records) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Record>> {
        self.records.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Oldest first.
    pub fn all(&self) -> Vec<Record> {
        self.lock().clone()
    }

    pub fn find(&self, which: impl Fn(&Record) -> bool) -> Option<Record> {
        self.lock().iter().rev().find(|r| which(r)).cloned()
    }

    pub fn add(&self, mut record: Record) {
        let mut list = self.lock();
        record.number = list.last().map_or(0, |r| r.number) + 1;
        list.push(record);
        let extra = list.len().saturating_sub(MAX_RECORDS);
        list.drain(..extra);
        self.write(&list);
    }

    /// Drops entries, never files.
    pub fn retain(&self, keep: impl Fn(&Record) -> bool) {
        let mut list = self.lock();
        let before = list.len();
        list.retain(|r| keep(r));
        if list.len() != before {
            self.write(&list);
        }
    }

    pub fn clear(&self) {
        self.lock().clear();
        let _ = std::fs::remove_file(&self.path);
    }

    fn write(&self, list: &[Record]) {
        let tmp = self.path.with_extension("tmp");
        if let Ok(data) = serde_json::to_vec(list) {
            if let Some(dir) = self.path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if std::fs::write(&tmp, data).is_ok() {
                let _ = std::fs::rename(&tmp, &self.path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(url: &str, status: Status) -> Item {
        Item { url: url.into(), status, file_name: "a.zip".into(), total: Some(10), ..Item::default() }
    }

    #[test]
    fn keeps_no_credentials() {
        assert_eq!(clean_url("https://u:p@x.example/a?id=1#f"), "https://x.example/a?id=1");
        assert_eq!(clean_url("https://x.example/a?id=1&access_token=s3cret"), "https://x.example/a");
        let magnet = "magnet:?xt=urn:btih:0123456789012345678901234567890123456789&tr=https://t.example/passkey/announce";
        assert_eq!(clean_url(magnet), "magnet:?xt=urn:btih:0123456789012345678901234567890123456789");
    }

    #[test]
    fn records_only_what_is_over_and_not_private() {
        assert!(Record::of(&item("https://x.example/a", Status::Paused), Route::Direct, 1).is_none());
        let private = Item { incognito: true, ..item("https://x.example/a", Status::Completed) };
        assert!(Record::of(&private, Route::Direct, 1).is_none());
        let r = Record::of(&item("https://x.example/a", Status::Completed), Route::Tor, 1).unwrap();
        assert_eq!((r.host.as_str(), r.size, r.ok, r.route), ("x.example", 10, true, Route::Tor));
    }

    #[test]
    fn sums_up_and_exports() {
        let record =
            |at, host: &str, size, ok| Record { at, host: host.into(), size, ok, name: "=1+1".into(), ..Record::default() };
        let list = [record(0, "old", 1, true), record(100, "a", 5, true), record(200, "b", 9, true), record(300, "a", 0, false)];
        let s = summarize(&list, 100);
        assert_eq!((s.completed, s.failed, s.bytes), (2, 1, 14));
        assert_eq!(s.hosts[0], Total { name: "b".into(), count: 1, bytes: 9 });
        let csv = export(&list, true);
        assert!(csv.contains("\"'=1+1\"") && !csv.contains("http"), "{csv}");
        assert!(serde_json::from_str::<serde_json::Value>(&export(&list, false)).is_ok());
    }

    #[test]
    fn survives_a_restart_and_clears() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("history.json");
        let h = History::load(path.clone());
        h.add(Record { name: "a".into(), ..Record::default() });
        h.add(Record { name: "b".into(), ..Record::default() });
        assert_eq!(History::load(path.clone()).all().iter().map(|r| r.number).collect::<Vec<_>>(), [1, 2]);
        h.retain(|r| r.name != "a");
        assert_eq!(History::load(path.clone()).all().len(), 1);
        h.clear();
        assert!(!path.exists());
    }
}
