//! Copies finished downloads to cloud storage, with the Proton Drive CLI or
//! rclone. The file always passes through this computer first.

use crate::{
    bundle, components,
    job::{Ctx, Live},
    model::{Destination, Route},
    net::Router,
    process,
    secret::Vault,
    Error, Result,
};
use serde::Serialize;
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

/// A value the user has to enter.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    pub key: &'static str,
    /// Hidden while typing and kept in the vault.
    pub secret: bool,
    pub optional: bool,
    /// rclone expects these in its own encoding.
    #[serde(skip)]
    obscured: bool,
}

const fn field(key: &'static str) -> Field {
    Field { key, secret: false, optional: false, obscured: false }
}
const fn optional(key: &'static str) -> Field {
    Field { optional: true, ..field(key) }
}
/// A key or token.
const fn key(key: &'static str) -> Field {
    Field { secret: true, ..field(key) }
}
const fn password(key: &'static str) -> Field {
    Field { secret: true, obscured: true, ..field(key) }
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Service {
    pub id: &'static str,
    pub name: &'static str,
    /// Empty: sign in through the browser.
    pub fields: &'static [Field],
}

const fn service(id: &'static str, name: &'static str, fields: &'static [Field]) -> Service {
    Service { id, name, fields }
}

pub const SERVICES: [Service; 26] = [
    service("proton", "Proton Drive", &[]),
    service("drive", "Google Drive", &[]),
    service("onedrive", "Microsoft OneDrive", &[]),
    service("dropbox", "Dropbox", &[]),
    service("box", "Box", &[]),
    service("pcloud", "pCloud", &[]),
    service("yandex", "Yandex Disk", &[]),
    service("hidrive", "HiDrive", &[]),
    service("webdav", "WebDAV / Nextcloud", &[field("url"), field("user"), password("pass")]),
    service("mega", "MEGA", &[field("user"), password("pass")]),
    service("filen", "Filen", &[field("email"), password("password"), password("api_key")]),
    service("internxt", "Internxt", &[field("email"), password("pass")]),
    service("koofr", "Koofr", &[field("user"), password("password")]),
    service("s3", "S3", &[field("endpoint"), optional("region"), field("access_key_id"), key("secret_access_key")]),
    service("b2", "Backblaze B2", &[field("account"), key("key")]),
    service("azureblob", "Azure Blob Storage", &[field("account"), key("key")]),
    service("storj", "Storj", &[key("access_grant")]),
    service("sftp", "SFTP", &[field("host"), optional("port"), field("user"), password("pass")]),
    service("ftp", "FTP", &[field("host"), optional("port"), field("user"), password("pass")]),
    service("smb", "SMB", &[field("host"), field("user"), password("pass")]),
    service("seafile", "Seafile", &[field("url"), field("user"), password("pass"), field("library")]),
    service("opendrive", "OpenDrive", &[field("username"), password("password")]),
    service("pixeldrain", "Pixeldrain", &[key("api_key")]),
    service("gofile", "Gofile", &[key("access_token")]),
    service("fichier", "1fichier", &[key("api_key")]),
    service("internetarchive", "Internet Archive", &[field("access_key_id"), key("secret_access_key")]),
];

pub fn service_of(kind: &str) -> Result<&'static Service> {
    SERVICES.iter().find(|s| s.id == kind).ok_or(Error::Invalid("unknown storage service"))
}

/// Name of the vault entry with a value of a destination.
pub fn vault_key(destination: &str, field: &str) -> String {
    format!("storage:{destination}:{field}")
}

/// Password of rclone's own configuration, which holds browser sign-ins.
pub const CONFIG_KEY: &str = "rclone";

pub struct Tools {
    pub components: PathBuf,
    pub config: PathBuf,
    pub net: Arc<Router>,
    pub route: Route,
    pub vault: Vault,
}

fn program(components: &Path, id: &'static str) -> Result<PathBuf> {
    let c = components::find(id)?;
    if c.installed(components) {
        Ok(c.path(components))
    } else {
        Err(Error::Missing(id))
    }
}

/// Names of remotes may not contain special characters.
fn remote(d: &Destination) -> String {
    let id: String = d.id.chars().filter(char::is_ascii_alphanumeric).collect();
    format!("dd{id}")
}

/// Path at the destination, without anything that could leave it.
fn folder(d: &Destination) -> String {
    let parts: Vec<&str> =
        d.path.split(['/', '\\']).map(str::trim).filter(|p| !p.is_empty() && *p != "." && *p != "..").collect();
    parts.join("/")
}

impl Tools {
    async fn rclone(&self, d: &Destination) -> Result<tokio::process::Command> {
        let service = service_of(&d.kind)?;
        let exe = program(&self.components, "rclone")?;
        let mut cmd = process::command(&exe);
        cmd.arg("--config").arg(&self.config).args(["--ask-password=false", "--use-json-log", "--log-level", "NOTICE"]);
        cmd.env("RCLONE_CONFIG_PASS", self.vault.get(CONFIG_KEY).map_or("", String::as_str));
        // Everything the user has typed in goes through the environment:
        // command lines can be seen by other programs and end up in logs.
        if !service.fields.is_empty() {
            let name = remote(d).to_uppercase();
            cmd.env(format!("RCLONE_CONFIG_{name}_TYPE"), service.id);
            for f in service.fields {
                let Some(value) = self.vault.get(&vault_key(&d.id, f.key)).filter(|v| !v.is_empty()) else {
                    if f.optional {
                        continue;
                    }
                    return Err(Error::Invalid("the storage service is not set up completely"));
                };
                let value = if f.obscured { obscure(&exe, value).await? } else { value.clone() };
                cmd.env(format!("RCLONE_CONFIG_{name}_{}", f.key.to_uppercase()), value);
            }
            let extra = match service.id {
                "s3" => Some(("PROVIDER", "Other")),
                "webdav" => Some(("VENDOR", "other")),
                "ftp" => Some(("EXPLICIT_TLS", "true")),
                _ => None,
            };
            if let Some((k, v)) = extra {
                cmd.env(format!("RCLONE_CONFIG_{name}_{k}"), v);
            }
        }
        self.net.ready(self.route).await?;
        if self.route != Route::Direct {
            if service.id == "smb" {
                return Err(Error::Invalid("this service cannot be reached through the chosen route"));
            }
            let url = self.net.socks_url(self.route, "storage").await?;
            for k in ["HTTP_PROXY", "HTTPS_PROXY"] {
                cmd.env(k, &url);
            }
            // These do not speak HTTP and have settings of their own.
            let bare = url.split_once("://").map_or(url.as_str(), |(_, r)| r);
            cmd.env("RCLONE_SFTP_SOCKS_PROXY", bare).env("RCLONE_FTP_SOCKS_PROXY", bare);
        }
        Ok(cmd)
    }

    fn proton(&self) -> Result<tokio::process::Command> {
        // The program has no proxy settings, so anything but the system's own
        // connection would silently be ignored.
        match self.route {
            Route::Direct => {}
            Route::Vpn => drop(self.net.vpn()?),
            _ => return Err(Error::Invalid("this service cannot be reached through the chosen route")),
        }
        Ok(process::command(program(&self.components, "proton")?))
    }

    /// Signs in through the browser and waits until that is done.
    pub async fn sign_in(&self, d: &Destination, show: impl Fn(&str)) -> Result<()> {
        if d.kind == "proton" {
            let mut cmd = self.proton()?;
            cmd.args(["auth", "login", "--json"]).stdout(Stdio::piped()).stderr(Stdio::piped());
            return proton_login(cmd, show).await;
        }
        if !service_of(&d.kind)?.fields.is_empty() {
            return Ok(());
        }
        self.protect_config().await?;
        let mut cmd = self.rclone(d).await?;
        cmd.args(["config", "create", &remote(d), &d.kind]);
        output(&mut cmd).await?;
        // Never leave sign-ins behind in plain text.
        if !encrypted(&self.config) {
            let _ = std::fs::remove_file(&self.config);
            return Err(Error::Invalid("the sign-in could not be stored safely"));
        }
        Ok(())
    }

    /// rclone writes plain text until a password has been set once.
    async fn protect_config(&self) -> Result<()> {
        if encrypted(&self.config) {
            return Ok(());
        }
        let password =
            self.vault.get(CONFIG_KEY).filter(|p| p.len() >= 32).ok_or(Error::Invalid("the configuration has no key"))?;
        let _ = std::fs::remove_file(&self.config);
        let mut cmd = process::command(program(&self.components, "rclone")?);
        cmd.arg("--config").arg(&self.config);
        // The command only prints the variable; the value stays off the
        // command line.
        cmd.args(["config", "encryption", "set", "--password-command", "cmd.exe /d /c echo %DOWNDRAFT_KEY%"]);
        cmd.env("DOWNDRAFT_KEY", password);
        output(&mut cmd).await?;
        if encrypted(&self.config) {
            Ok(())
        } else {
            Err(Error::Invalid("the sign-in could not be stored safely"))
        }
    }

    /// Lists the target folder to see whether everything works.
    pub async fn check(&self, d: &Destination) -> Result<()> {
        let mut cmd = if d.kind == "proton" {
            let mut c = self.proton()?;
            c.args(["filesystem", "info", "/my-files", "--json"]);
            c
        } else {
            let mut c = self.rclone(d).await?;
            c.args(["lsf", "--max-depth", "1", "--dirs-only", "--contimeout", "20s", "--timeout", "30s", "--retries", "1"]);
            c.arg(format!("{}:", remote(d)));
            c
        };
        output(&mut cmd).await.map(drop)
    }

    /// Forgets a browser sign-in.
    pub async fn forget(&self, d: &Destination) -> Result<()> {
        if d.kind == "proton" || !service_of(&d.kind)?.fields.is_empty() || !self.config.is_file() {
            return Ok(());
        }
        let mut cmd = self.rclone(d).await?;
        cmd.args(["config", "delete", &remote(d)]);
        output(&mut cmd).await.map(drop)
    }

    pub async fn upload(&self, d: &Destination, path: &Path, live: &Arc<Live>) -> Result<()> {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let folder = folder(d);
        if d.kind == "proton" {
            let mut parent = "/my-files".to_owned();
            for part in folder.split('/').filter(|p| !p.is_empty()) {
                let mut c = self.proton()?;
                c.args(["filesystem", "create-folder", &parent, part, "--json"]);
                // Usually it exists already. Real problems show up below.
                let _ = output(&mut c).await;
                parent = format!("{parent}/{part}");
            }
            let mut c = self.proton()?;
            c.args(["filesystem", "upload"]).arg(path).arg(&parent).args(["--json", "--skip-thumbnails"]);
            c.args(["--file-conflict-strategy", "rename", "--folder-conflict-strategy", "rename"]);
            return output(&mut c).await.map(drop);
        }
        let mut c = self.rclone(d).await?;
        let target = [folder.as_str(), &name].iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join("/");
        c.arg(if path.is_dir() { "copy" } else { "copyto" }).arg(path).arg(format!("{}:{target}", remote(d)));
        c.args(["--stats", "1s", "--stats-log-level", "NOTICE", "--retries", "3"]);
        c.stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = process::spawn(&mut c)?;
        let mut lines = BufReader::new(child.stderr.take().expect("stderr is piped")).lines();
        let mut problem = String::new();
        while let Ok(Some(line)) = lines.next_line().await {
            let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
            if let (Some(done), Some(total)) = (v["stats"]["bytes"].as_f64(), v["stats"]["totalBytes"].as_f64()) {
                live.set_percent((total > 0.0).then(|| (done / total * 100.0).min(100.0) as u8));
            } else if matches!(v["level"].as_str(), Some("error" | "critical")) {
                problem = v["msg"].as_str().unwrap_or("").to_owned();
            }
        }
        live.set_percent(None);
        if child.wait().await?.success() {
            Ok(())
        } else {
            Err(refused(&problem))
        }
    }
}

/// On Windows the program does not manage to open the browser. It prints the
/// address, though, and then waits until the user has signed in there.
async fn proton_login(mut cmd: tokio::process::Command, show: impl Fn(&str)) -> Result<()> {
    let mut child = process::spawn(&mut cmd)?;
    let mut lines = BufReader::new(child.stdout.take().expect("stdout is piped")).lines();
    let mut err = child.stderr.take().expect("stderr is piped");
    let errors = tokio::spawn(async move {
        let mut text = Vec::new();
        let _ = err.read_to_end(&mut text).await;
        String::from_utf8_lossy(&text).into_owned()
    });
    let mut last = String::new();
    while let Ok(Some(line)) = lines.next_line().await {
        match sign_in_url(&line) {
            Some(url) => show(&url),
            None if !line.trim().is_empty() => last = line,
            None => {}
        }
    }
    if child.wait().await?.success() {
        return Ok(());
    }
    let text = errors.await.unwrap_or_default();
    Err(refused(if text.trim().is_empty() { &last } else { &text }))
}

/// Only pages of Proton are ever opened.
fn sign_in_url(line: &str) -> Option<String> {
    let v: Value = serde_json::from_str(line).ok()?;
    let url = url::Url::parse(v["signInUrl"].as_str()?).ok()?;
    let host = url.host_str()?;
    (url.scheme() == "https" && (host == "proton.me" || host.ends_with(".proton.me"))).then(|| url.into())
}

fn encrypted(config: &Path) -> bool {
    std::fs::read_to_string(config).is_ok_and(|t| t.lines().any(|l| l.trim() == "RCLONE_ENCRYPT_V0:"))
}

async fn obscure(exe: &Path, value: &str) -> Result<String> {
    let mut cmd = process::command(exe);
    cmd.args(["obscure", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = process::spawn(&mut cmd)?;
    let mut input = child.stdin.take().expect("stdin is piped");
    input.write_all(value.as_bytes()).await?;
    drop(input);
    let out = child.wait_with_output().await?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if out.status.success() && !text.is_empty() {
        Ok(text)
    } else {
        Err(Error::Invalid("the password could not be prepared"))
    }
}

/// The reason a helper gives, shortened and without control characters.
fn refused(message: &str) -> Error {
    let line = message.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("the storage service refused the request");
    let text =
        serde_json::from_str::<Value>(line).ok().and_then(|v| v["msg"].as_str().map(str::to_owned)).unwrap_or(line.to_owned());
    Error::Provider(text.chars().filter(|c| !c.is_control()).take(300).collect())
}

async fn output(cmd: &mut tokio::process::Command) -> Result<String> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = process::spawn(cmd)?;
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let (mut o, mut e) = (child.stdout.take().expect("stdout is piped"), child.stderr.take().expect("stderr is piped"));
    let (a, b) = tokio::join!(o.read_to_end(&mut out), e.read_to_end(&mut err));
    a.and(b)?;
    if child.wait().await?.success() {
        return Ok(String::from_utf8_lossy(&out).into_owned());
    }
    let text = if err.iter().all(u8::is_ascii_whitespace) { out } else { err };
    Err(refused(&String::from_utf8_lossy(&text)))
}

/// Copies a finished download. Returns whether the local copy was removed.
pub async fn upload(ctx: &Ctx, d: &Destination, path: &Path) -> Result<bool> {
    let tools = ctx.engine()?.storage_tools(ctx.settings.route);
    let before = bundle::size(path);
    ctx.cancellable(tools.upload(d, path, &ctx.live)).await??;
    // Only if nothing has touched the file in the meantime.
    if !d.delete_local || bundle::size(path) != before {
        return Ok(false);
    }
    let gone = if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
    Ok(gone.is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::{tor::Tor, RouteConfig};

    fn tools(root: &Path) -> Tools {
        Tools {
            components: root.join("components"),
            config: root.join("rclone.conf"),
            net: Router::new(RouteConfig::default(), Tor::new(root.join("tor"))),
            route: Route::Direct,
            vault: Vault::from([(CONFIG_KEY.into(), crate::random_hex(32))]),
        }
    }

    #[test]
    fn only_proton_can_ask_for_a_sign_in() {
        let ask = |u: &str| sign_in_url(&serde_json::json!({ "signInUrl": u }).to_string());
        assert!(ask("https://account.proton.me/desktop/login?app=drive#x=1").is_some());
        for bad in ["http://account.proton.me/", "https://proton.me.evil.example/", "file:///c:/x", "javascript:1"] {
            assert_eq!(ask(bad), None);
        }
        assert_eq!(sign_in_url("Waiting"), None);
    }

    #[test]
    fn target_paths_stay_inside() {
        let d = |p: &str| folder(&Destination { path: p.into(), ..Destination::default() });
        assert_eq!([d(""), d("/a//b/"), d("..\\..\\x")], ["", "a/b", "x"]);
        assert_eq!(remote(&Destination { id: "a-1:x".into(), ..Destination::default() }), "dda1x");
    }

    #[tokio::test]
    async fn protected_routes_never_use_helpers_that_ignore_them() {
        let d = tempfile::tempdir().unwrap();
        let dest = Destination { kind: "proton".into(), ..Destination::default() };
        for (route, code) in [(Route::Tor, "invalid"), (Route::Proxy, "invalid"), (Route::Direct, "missing")] {
            let t = Tools { route, ..tools(d.path()) };
            assert_eq!(t.check(&dest).await.unwrap_err().code(), code);
        }
    }

    /// The real program has to tell where to sign in. Nobody does so here.
    #[tokio::test]
    #[ignore = "downloads the Proton Drive CLI"]
    async fn proton_tells_where_to_sign_in() {
        let d = tempfile::tempdir().unwrap();
        let t = tools(d.path());
        components::find("proton").unwrap().install(&reqwest::Client::new(), &t.components, |_| {}).await.unwrap();
        let dest = Destination { kind: "proton".into(), ..Destination::default() };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let show = move |u: &str| drop(tx.send(u.to_owned()));
        tokio::select! {
            r = t.sign_in(&dest, show) => panic!("ended early: {r:?}"),
            url = rx.recv() => assert!(url.unwrap().contains("proton.me/")),
            () = tokio::time::sleep(std::time::Duration::from_secs(90)) => panic!("no address"),
        }
    }

    /// Uses the real rclone, so it only runs on the build server.
    #[tokio::test]
    #[ignore = "downloads rclone"]
    async fn copies_with_rclone() {
        let d = tempfile::tempdir().unwrap();
        let t = tools(d.path());
        components::find("rclone").unwrap().install(&reqwest::Client::new(), &t.components, |_| {}).await.unwrap();
        t.protect_config().await.unwrap();
        assert!(encrypted(&t.config));

        // A WebDAV server with a password, provided by rclone itself.
        let exe = program(&t.components, "rclone").unwrap();
        let served = d.path().join("served");
        std::fs::create_dir(&served).unwrap();
        let mut server = process::command(&exe);
        server.args(["serve", "webdav", "--addr", "127.0.0.1:47699", "--user", "me", "--pass", "p w%\"1"]).arg(&served);
        let _server = process::spawn(&mut server).unwrap();
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;

        let dest = Destination { id: "w1".into(), kind: "webdav".into(), path: "in/box".into(), ..Destination::default() };
        let mut t = t;
        for (k, v) in [("url", "http://127.0.0.1:47699"), ("user", "me"), ("pass", "p w%\"1")] {
            t.vault.insert(vault_key("w1", k), v.into());
        }
        t.check(&dest).await.unwrap();
        let (file, dir) = (d.path().join("a b.bin"), d.path().join("set"));
        std::fs::write(&file, vec![7u8; 3 << 20]).unwrap();
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/x.txt"), "x").unwrap();
        let live = Arc::new(Live::new(0));
        t.upload(&dest, &file, &live).await.unwrap();
        t.upload(&dest, &dir, &live).await.unwrap();
        assert_eq!(std::fs::metadata(served.join("in/box/a b.bin")).unwrap().len(), 3 << 20);
        assert!(served.join("in/box/set/sub/x.txt").is_file());
        t.vault.insert(vault_key("w1", "pass"), "wrong".into());
        assert_eq!(t.check(&dest).await.unwrap_err().code(), "provider");
        // The error never repeats what was typed in.
        assert!(!t.check(&dest).await.unwrap_err().to_string().contains("wrong"));
    }
}
