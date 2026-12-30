//! Saves and restores the configuration. Keys and passwords are only part of
//! it if the user sets a password for them; then they are encrypted with it.
//! They never leave this PC in the clear.

use crate::{
    model::{self, Queue, Settings},
    secret::{self, Vault},
    Error, Result,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const FORMAT: &str = "downdraft-backup";
const VERSION: u32 = 1;
/// Kept apart from anything else the same password might protect.
const CONTEXT: &[u8] = b"downdraft-backup-secrets-v1";
const ITERATIONS: u32 = 600_000;
pub const MIN_PASSWORD: usize = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sealed {
    iterations: u32,
    salt: String,
    nonce: String,
    tag: String,
    data: String,
}

#[derive(Serialize)]
struct Out<'a> {
    format: &'a str,
    version: u32,
    settings: &'a Settings,
    queues: &'a [Queue],
    #[serde(skip_serializing_if = "Option::is_none")]
    secrets: Option<Sealed>,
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
    /// Encrypted keys and passwords are in it.
    pub secrets: bool,
    /// Names of the settings that would get another value.
    pub changes: Vec<String>,
}

pub fn write(settings: &Settings, queues: &[Queue], secrets: Option<Sealed>) -> String {
    let mut settings = settings.clone();
    // Can contain a password, and consent is given per computer.
    settings.proxy_url.clear();
    settings.consent = Default::default();
    let out = Out { format: FORMAT, version: VERSION, settings: &settings, queues, secrets };
    serde_json::to_string_pretty(&out).unwrap_or_default()
}

/// Which entry of the vault belongs to something in `s`.
pub fn belongs(key: &str, s: &Settings) -> bool {
    match key.split(':').collect::<Vec<_>>()[..] {
        ["account", id] => s.accounts.iter().any(|a| a.id == id),
        ["news", id] => s.usenet.servers.iter().any(|a| a.id == id),
        ["indexer", id] => s.indexers.iter().any(|a| a.id == id),
        ["storage", id, _] => s.destinations.iter().any(|a| a.id == id),
        _ => false,
    }
}

fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let mut out = [0; N];
    if text.len() != 2 * N || !text.is_ascii() {
        return None;
    }
    for (n, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * n..2 * n + 2], 16).ok()?;
    }
    Some(out)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Encrypts the keys and passwords that belong to `settings`.
pub fn seal(vault: &Vault, settings: &Settings, password: &str) -> Result<Sealed> {
    if password.chars().count() < MIN_PASSWORD {
        return Err(Error::Invalid("the password for a backup needs at least 10 characters"));
    }
    let broken = || Error::Invalid("Windows could not encrypt the keys");
    let own: Vault = vault.iter().filter(|(k, _)| belongs(k, settings)).map(|(k, v)| (k.clone(), v.clone())).collect();
    let plain = serde_json::to_vec(&own).map_err(|_| broken())?;
    let salt: [u8; 16] = unhex(&crate::random_hex(16)).ok_or_else(broken)?;
    let nonce: [u8; 12] = unhex(&crate::random_hex(12)).ok_or_else(broken)?;
    let mut key = secret::derive(password.as_bytes(), &salt, ITERATIONS).ok_or_else(broken)?;
    let mut tag = [0; 16];
    let data = secret::aes_gcm(&key, &nonce, CONTEXT, &plain, &mut tag, true);
    key.fill(0);
    let data = STANDARD.encode(data.ok_or_else(broken)?);
    Ok(Sealed { iterations: ITERATIONS, salt: hex(&salt), nonce: hex(&nonce), tag: hex(&tag), data })
}

/// The keys and passwords of a backup.
pub fn open(text: &str, password: &str) -> Result<Vault> {
    let damaged = || Error::Invalid("the backup is damaged");
    let mut doc: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| damaged())?;
    let sealed: Sealed = serde_json::from_value(doc["secrets"].take()).map_err(|_| damaged())?;
    // A file may not ask for endless work, nor for hardly any.
    if !(100_000..=5_000_000).contains(&sealed.iterations) {
        return Err(damaged());
    }
    let salt: [u8; 16] = unhex(&sealed.salt).ok_or_else(damaged)?;
    let nonce: [u8; 12] = unhex(&sealed.nonce).ok_or_else(damaged)?;
    let mut tag: [u8; 16] = unhex(&sealed.tag).ok_or_else(damaged)?;
    let data = STANDARD.decode(&sealed.data).map_err(|_| damaged())?;
    let mut key = secret::derive(password.as_bytes(), &salt, sealed.iterations).ok_or_else(damaged)?;
    let plain = secret::aes_gcm(&key, &nonce, CONTEXT, &data, &mut tag, false);
    key.fill(0);
    let plain = plain.ok_or(Error::Invalid("wrong password for the keys in this backup"))?;
    serde_json::from_slice(&plain).map_err(|_| damaged())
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
    let secrets = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).is_ok_and(|d| d["secrets"].is_object());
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
        secrets,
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
        let text = write(&other, &[Queue::default()], None);
        assert!(!write(&now, &[], None).contains("hunter2"));
        let (s, queues) = read(&text, &now).unwrap();
        assert_eq!(s.accounts.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["there", "here"]);
        assert_eq!(
            (s.max_active, s.proxy_url.clone(), s.download_dir.clone(), queues.len()),
            (9, now.proxy_url.clone(), now.download_dir.clone(), 1)
        );
        let p = preview(&text, &now).unwrap();
        assert!(p.changes.contains(&"maxActive".to_owned()) && !p.changes.contains(&"downloadDir".to_owned()), "{p:?}");
    }

    #[cfg(windows)]
    #[test]
    fn keys_need_the_password_and_stay_unreadable() {
        let now = settings();
        let vault = Vault::from([("account:here".into(), "key-123".into()), ("account:gone".into(), "old".into())]);
        assert!(seal(&vault, &now, "too short").is_err());
        let sealed = seal(&vault, &now, "long enough password").unwrap();
        let text = write(&now, &[], Some(sealed));
        assert!(!text.contains("key-123") && !text.contains("long enough"));
        assert!(preview(&text, &now).unwrap().secrets && !preview(&write(&now, &[], None), &now).unwrap().secrets);
        let back = open(&text, "long enough password").unwrap();
        assert_eq!(back, Vault::from([("account:here".into(), "key-123".into())]));
        assert!(matches!(open(&text, "long enough passwore"), Err(Error::Invalid(m)) if m.contains("wrong password")));
        // Changed data does not decrypt, and absurd work is refused.
        let data = serde_json::from_str::<Value>(&text).unwrap()["secrets"]["data"].as_str().unwrap().to_owned();
        let flipped = if data.starts_with('A') { "B" } else { "A" };
        let tampered = text.replace(&data, &format!("{flipped}{}", &data[1..]));
        assert!(open(&tampered, "long enough password").is_err());
        assert!(open(&text.replace("600000", "4000000000"), "long enough password").is_err());
    }

    #[test]
    fn refuses_foreign_and_newer_files() {
        let now = settings();
        for bad in ["", "{}", "[1]", r#"{"format":"downdraft-backup","version":99,"settings":{}}"#] {
            assert!(read(bad, &now).is_err(), "{bad}");
        }
    }
}
