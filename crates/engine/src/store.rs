use crate::{
    model::{Item, Queue, Settings},
    secret, Result,
};
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, path::PathBuf};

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
}

#[derive(Default)]
pub struct State {
    pub settings: Settings,
    pub queues: Vec<Queue>,
    pub items: Vec<Item>,
}

/// Persists everything in one JSON file that is replaced atomically.
#[derive(Debug, Clone)]
pub struct Store {
    path: PathBuf,
}

impl Store {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn load(&self) -> State {
        let Ok(text) = fs::read(&self.path) else { return State::default() };
        let doc: Document = match serde_json::from_slice(&text) {
            Ok(doc) => doc,
            Err(_) => {
                // Keep the damaged file so nothing is lost for good.
                let _ = fs::rename(&self.path, self.path.with_extension("corrupt.json"));
                return State::default();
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
        State { settings: doc.settings, queues: doc.queues, items }
    }

    pub fn save(&self, state: State) -> Result<()> {
        let items = state.items.into_iter().map(|item| Record { sealed: secret::seal(&item.secrets), item }).collect();
        let doc = Document { settings: state.settings, queues: state.queues, items };
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("tmp");
        let mut f = fs::File::create(&tmp)?;
        f.write_all(&serde_json::to_vec(&doc).map_err(std::io::Error::other)?)?;
        f.sync_data()?;
        drop(f);
        fs::rename(&tmp, &self.path)?;
        Ok(())
    }
}
