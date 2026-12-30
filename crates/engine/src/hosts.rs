//! What has been learned about servers, to start better the next time. It
//! stays in one local file, is never sent anywhere and can be cleared.

use serde::{Deserialize, Serialize};
use std::{collections::HashMap, path::PathBuf, sync::Mutex};

/// The oldest entries make room beyond this many.
const MAX_HOSTS: usize = 500;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct HostProfile {
    pub ranges: bool,
    /// Connections that were still worth it.
    pub connections: u32,
    /// Best average speed of a download, bytes per second.
    pub rate: u64,
    /// Time until the server answers.
    pub latency_ms: u32,
    /// The server has turned connections away.
    pub throttles: bool,
    /// Failed downloads in a row.
    pub failures: u32,
    /// Milliseconds since 1970.
    pub seen: i64,
}

/// What one download has shown.
#[derive(Debug, Clone, Default)]
pub struct Observation {
    pub ranges: bool,
    pub connections: u32,
    pub rate: u64,
    pub latency_ms: u32,
    pub throttles: bool,
    pub failed: bool,
}

#[derive(Debug)]
pub struct Hosts {
    path: PathBuf,
    map: Mutex<HashMap<String, HostProfile>>,
}

impl Hosts {
    pub fn load(path: PathBuf) -> Self {
        let map = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { path, map: Mutex::new(map) }
    }

    pub fn get(&self, host: &str) -> Option<HostProfile> {
        self.map.lock().unwrap_or_else(|e| e.into_inner()).get(host).cloned()
    }

    pub fn all(&self) -> Vec<(String, HostProfile)> {
        let mut list: Vec<_> =
            self.map.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(h, p)| (h.clone(), p.clone())).collect();
        list.sort_by(|a, b| b.1.seen.cmp(&a.1.seen).then_with(|| a.0.cmp(&b.0)));
        list
    }

    pub fn record(&self, host: &str, seen: Observation, now: i64) {
        if host.is_empty() {
            return;
        }
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        let p = map.entry(host.into()).or_default();
        p.seen = now;
        if seen.failed {
            p.failures = p.failures.saturating_add(1);
        } else {
            p.failures = 0;
            p.ranges = seen.ranges;
            p.throttles = seen.throttles;
            if seen.connections > 0 {
                p.connections = seen.connections;
            }
            // A slow evening should not erase what the server can do at once.
            p.rate = if seen.rate >= p.rate { seen.rate } else { (p.rate * 3 + seen.rate) / 4 };
            if seen.latency_ms > 0 {
                p.latency_ms = seen.latency_ms;
            }
        }
        while map.len() > MAX_HOSTS {
            let Some(oldest) = map.iter().min_by_key(|(_, p)| p.seen).map(|(h, _)| h.clone()) else { break };
            map.remove(&oldest);
        }
        self.write(&map);
    }

    pub fn clear(&self) {
        self.map.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let _ = std::fs::remove_file(&self.path);
    }

    /// Losing this file costs nothing but a slower start, so errors are
    /// ignored.
    fn write(&self, map: &HashMap<String, HostProfile>) {
        let tmp = self.path.with_extension("tmp");
        if let Ok(data) = serde_json::to_vec(map) {
            if std::fs::write(&tmp, data).is_ok() {
                let _ = std::fs::rename(&tmp, &self.path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_and_forgets() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("hosts.json");
        let hosts = Hosts::load(path.clone());
        let seen = Observation { ranges: true, connections: 12, rate: 1000, latency_ms: 30, ..Observation::default() };
        hosts.record("a.example", seen, 1);
        hosts.record("a.example", Observation { failed: true, ..Observation::default() }, 2);
        let p = Hosts::load(path.clone()).get("a.example").unwrap();
        assert_eq!((p.connections, p.rate, p.failures, p.ranges), (12, 1000, 1, true));
        for i in 0..600 {
            hosts.record(&format!("h{i}"), Observation::default(), 10 + i);
        }
        assert_eq!(hosts.all().len(), MAX_HOSTS);
        assert!(hosts.get("a.example").is_none());
        hosts.clear();
        assert!(!path.exists() && hosts.all().is_empty());
    }
}
