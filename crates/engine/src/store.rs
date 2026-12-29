use crate::{
    model::{self, Item, Queue, Settings},
    secret::{self, Vault},
    Result,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering::Relaxed},
        Arc,
    },
};

#[derive(Serialize, Deserialize)]
struct Record {
    #[serde(flatten)]
    item: Item,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sealed: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Document {
    settings: Settings,
    queues: Vec<Queue>,
    items: Vec<Record>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vault: Option<String>,
}

/// Vault entries for settings that contain credentials. They are part of
/// [`Settings`] at run time but never written in plain text.
const PROXY: &str = "settings.proxyUrl";

#[derive(Default)]
pub struct State {
    pub settings: Settings,
    pub queues: Vec<Queue>,
    pub items: Vec<Item>,
    pub vault: Vault,
}

/// Persists everything in one JSON file that is replaced atomically. A second
/// one holds the settings and accounts, but never the list, for the case that
/// the first gets damaged.
#[derive(Debug, Clone)]
pub struct Store {
    path: PathBuf,
    /// Hash of what the second file contains.
    kept: Arc<AtomicU64>,
}

impl Store {
    pub fn new(path: PathBuf) -> Self {
        Self { path, kept: Arc::default() }
    }

    pub fn load(&self) -> State {
        let Ok(text) = fs::read(&self.path) else { return State::default() };
        let backup = self.path.with_extension("backup.json");
        let parse = |text: &[u8]| {
            let mut value: serde_json::Value = serde_json::from_slice(text)?;
            if let Some(s) = value.get_mut("settings") {
                model::migrate(s);
            }
            serde_json::from_value(value)
        };
        let doc: Document = match parse(&text) {
            Ok(doc) => doc,
            Err(_) => {
                // Keep the damaged file so nothing is lost for good.
                let _ = fs::rename(&self.path, self.path.with_extension("corrupt.json"));
                match fs::read(backup).ok().and_then(|text| parse(&text).ok()) {
                    Some(doc) => doc,
                    None => return State::default(),
                }
            }
        };
        let items = doc
            .items
            .into_iter()
            .map(|r| {
                let mut item = r.item;
                item.secrets = r.sealed.as_deref().and_then(secret::open).unwrap_or_default();
                item
            })
            .collect();
        let mut settings = doc.settings;
        let mut vault: Vault = doc.vault.as_deref().and_then(secret::open).unwrap_or_default();
        if let Some(v) = vault.remove(PROXY) {
            settings.proxy_url = v;
        }
        // Version 0.1 paired with the browser extension.
        vault.remove("settings.browserToken");
        State { settings, queues: doc.queues, items, vault }
    }

    pub fn save(&self, mut state: State) -> Result<()> {
        let mut vault = state.vault;
        if !state.settings.proxy_url.is_empty() {
            vault.insert(PROXY.into(), std::mem::take(&mut state.settings.proxy_url));
        }
        let mut hash = DefaultHasher::new();
        serde_json::to_string(&(&state.settings, &state.queues)).map_err(std::io::Error::other)?.hash(&mut hash);
        let mut secrets: Vec<_> = vault.iter().collect();
        secrets.sort();
        secrets.hash(&mut hash);
        let hash = hash.finish();
        let vault = if vault.is_empty() { None } else { secret::seal_value(&vault) };
        let items = state.items.into_iter().map(|item| Record { sealed: secret::seal(&item.secrets), item }).collect();
        let mut doc = Document { settings: state.settings, queues: state.queues, items, vault };
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        replace(&self.path, &doc)?;
        if self.kept.load(Relaxed) != hash {
            doc.items.clear();
            replace(&self.path.with_extension("backup.json"), &doc)?;
            self.kept.store(hash, Relaxed);
        }
        Ok(())
    }
}

fn replace(path: &Path, doc: &Document) -> Result<()> {
    let tmp = path.with_extension("tmp");
    let mut f = fs::File::create(&tmp)?;
    f.write_all(&serde_json::to_vec(doc).map_err(std::io::Error::other)?)?;
    f.sync_data()?;
    drop(f);
    Ok(fs::rename(&tmp, path)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Route;

    #[cfg(windows)]
    #[test]
    fn credentials_never_reach_the_disk_in_plain_text() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::new(d.path().join("state.json"));
        let mut state = State::default();
        state.settings.proxy_url = "socks5://me:hunter2@proxy.example".into();
        state.vault.insert("account:1".into(), "hunter2-key".into());
        store.save(state).unwrap();
        let text = fs::read_to_string(d.path().join("state.json")).unwrap();
        assert!(text.contains("proxyUrl") && !text.contains("hunter2"));
        for damaged in [false, true] {
            if damaged {
                fs::write(d.path().join("state.json"), &text[..text.len() / 2]).unwrap();
            }
            let back = store.load();
            assert_eq!(back.settings.proxy_url, "socks5://me:hunter2@proxy.example");
            assert_eq!(back.vault["account:1"], "hunter2-key");
        }
    }

    #[test]
    fn upgrades_settings_of_the_first_version() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("state.json");
        let old = r#"{"settings":{"downloadDir":"D:\\dl","useCategoryDirs":true,"theme":"light","language":"system",
            "userAgent":"Mozilla/5.0 Downdraft/0.1.0","proxyMode":"manual","proxyUrl":"http://p:1","maxActive":7,
            "categories":[{"id":"video","extensions":["mp4","iso"],"dir":"Filme"}]}}"#;
        fs::write(&path, old).unwrap();
        let s = Store::new(path).load().settings;
        assert_eq!((s.use_category_dirs, s.theme.as_str(), s.language.as_str()), (false, "light", "en"));
        assert_eq!((s.route, s.proxy_url.as_str(), s.max_active), (Route::Proxy, "http://p:1", 7));
        assert!(s.user_agent.contains("Firefox") && !s.user_agent.contains("Downdraft"));
        // Own folders and extensions win over new built-in types.
        assert_eq!(s.category("video").unwrap().dir, PathBuf::from("Filme"));
        assert_eq!((s.category_of("a.iso"), s.category_of("a.epub")), ("video", "ebook"));
        assert!(s.scans("program") && !s.scans("video") && s.scans("other"));
    }
}
