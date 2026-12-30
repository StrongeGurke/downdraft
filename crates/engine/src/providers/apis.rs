//! The individual services, written from their public documentation.

use super::{AccountInfo, Api, Body, CacheState, Direct, Feed, Order, Playable, Remote, RemoteFile, SignIn};
use crate::{
    model::{SeedMode, SourceKind},
    Error, Result, StreamWish,
};
use serde_json::{json, Value};
use url::Url;

const TORBOX: &str = "https://api.torbox.app/v1/api";
const REAL: &str = "https://api.real-debrid.com/rest/1.0";
const ALL: &str = "https://api.alldebrid.com";
const PREMIUMIZE: &str = "https://www.premiumize.me/api";
const DLINK: &str = "https://debrid-link.com/api/v2";
const OFFCLOUD: &str = "https://offcloud.com/api";
const DEEP: &str = "https://www.deepbrid.com/api/v1";
const PUTIO: &str = "https://api.put.io/v2";
const FICHIER: &str = "https://api.1fichier.com/v1";

const BEARER: Option<&str> = Some("Bearer");
const TOKEN: Option<&str> = Some("Token");

/// Ids come as numbers or strings.
fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn number(v: &Value) -> f64 {
    v.as_f64().or_else(|| v.as_str()?.split_whitespace().next()?.parse().ok()).unwrap_or(0.0)
}

fn size(v: &Value) -> u64 {
    number(v).max(0.0) as u64
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn unexpected() -> Error {
    Error::Provider("the service sent an unexpected answer".into())
}

fn id_of(v: &Value) -> Result<String> {
    // Ids become part of addresses.
    let id = text(v);
    let clean = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_=".contains(&b));
    clean.then_some(id).ok_or_else(unexpected)
}

fn direct(url: &Value, name: &Value) -> Result<Direct> {
    let url = crate::http::parse_url(url.as_str().ok_or_else(unexpected)?)?;
    Ok(Direct { url, name: name.as_str().filter(|n| !n.is_empty()).map(crate::file::sanitize) })
}

fn enc(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string()
}

fn unsupported<T>() -> Result<T> {
    Err(Error::Invalid("this provider does not support that"))
}

/// Splits `kind/id/file`.
fn parts(reference: &str) -> (&str, &str, &str) {
    let mut it = reference.splitn(3, '/');
    (it.next().unwrap_or(""), it.next().unwrap_or(""), it.next().unwrap_or(""))
}

impl Api {
    async fn get(&self, url: String) -> Result<Value> {
        self.call("GET", &url, BEARER, Body::None).await
    }

    async fn post(&self, url: String, fields: Vec<(&'static str, String)>) -> Result<Value> {
        self.call("POST", &url, BEARER, Body::Form(fields)).await
    }

    pub async fn account(&self) -> Result<AccountInfo> {
        let info = |user: &Value, plan: &str, expires: &Value| AccountInfo {
            user: text(user),
            plan: plan.into(),
            expires: text(expires),
            ..AccountInfo::default()
        };
        let premium = |yes: bool| if yes { "Premium" } else { "Free" };
        Ok(match self.provider.id {
            "torbox" => {
                let v = self.get(format!("{TORBOX}/user/me")).await?;
                let d = &v["data"];
                let plan = ["Free", "Essential", "Pro", "Standard"].get(size(&d["plan"]) as usize).copied().unwrap_or("");
                let mut a = info(&d["email"], plan, &d["premium_expires_at"]);
                if let Ok(v) = self.get(format!("{TORBOX}/user/stats?general=true&bandwidth=false")).await {
                    let g = &v["data"]["general"];
                    (a.downloaded, a.airlocked) = (size(&g["total_downloaded"]), size(&g["airlocked_downloads"]));
                }
                a
            }
            "realdebrid" => {
                let v = self.get(format!("{REAL}/user")).await?;
                info(&v["username"], premium(v["type"] == "premium"), &v["expiration"])
            }
            "alldebrid" => {
                let v = self.get(format!("{ALL}/v4/user")).await?;
                let u = &v["data"]["user"];
                info(&u["username"], premium(u["isPremium"] == true), &u["premiumUntil"])
            }
            "premiumize" => {
                let v = self.get(format!("{PREMIUMIZE}/account/info")).await?;
                info(&v["customer_id"], premium(number(&v["premium_until"]) > 0.0), &v["premium_until"])
            }
            "debridlink" => {
                let v = self.get(format!("{DLINK}/account/infos")).await?;
                let u = &v["value"];
                let until = chrono::Utc::now().timestamp() + number(&u["premiumLeft"]) as i64;
                info(&u["username"], premium(number(&u["accountType"]) > 0.0), &json!(until))
            }
            "offcloud" => {
                // There is no account call; a status query proves the key.
                let url = format!("{OFFCLOUD}/cache?key={}", enc(self.key.trim()));
                self.call("POST", &url, None, Body::Json(json!({ "hashes": [] }))).await?;
                AccountInfo::default()
            }
            "deepbrid" => {
                let v = self.get(format!("{DEEP}/user")).await?;
                info(&v["username"], premium(v["type"] == "premium"), &v["expiration"])
            }
            "putio" => {
                let v = self.call("GET", &format!("{PUTIO}/account/info"), TOKEN, Body::None).await?;
                info(&v["info"]["username"], premium(v["info"]["account_status"] == "active"), &v["info"]["plan_expiration_date"])
            }
            "onefichier" => {
                let v = self.call("POST", &format!("{FICHIER}/user/info.cgi"), BEARER, Body::Json(json!({}))).await?;
                info(&v["email"], premium(number(&v["offer"]) > 0.0), &v["subscription_end"])
            }
            _ => return unsupported(),
        })
    }

    /// Hands something over and returns its id there.
    pub async fn submit(&self, order: Order, password: &str, seed: SeedMode, cached_only: bool) -> Result<String> {
        let password = password.to_owned();
        match (self.provider.id, order) {
            ("torbox", order) => {
                let (path, id, fields, file) = match order {
                    Order::Magnet(m) => ("torrents/createtorrent", "torrent_id", vec![("magnet", m)], None),
                    Order::File(SourceKind::Torrent, n, d) => ("torrents/createtorrent", "torrent_id", vec![], Some((n, d))),
                    Order::File(SourceKind::Nzb, n, d) => {
                        ("usenet/createusenetdownload", "usenetdownload_id", vec![("password", password)], Some((n, d)))
                    }
                    Order::Link(l) => {
                        ("webdl/createwebdownload", "webdownload_id", vec![("link", l), ("password", password)], None)
                    }
                };
                let mut fields = fields;
                if path.starts_with("torrents") {
                    // Their numbers for automatic, always and never.
                    let seed = match seed {
                        SeedMode::Always => "2",
                        SeedMode::Never => "3",
                        _ => "1",
                    };
                    fields.push(("seed", seed.into()));
                    // Holds even if the entry leaves the cache in between.
                    if cached_only {
                        fields.push(("add_only_if_cached", "true".into()));
                    }
                }
                let fields = fields.into_iter().filter(|f| !f.1.is_empty()).collect();
                let body = match file {
                    Some((name, data)) => Body::Upload(fields, "file", name, data),
                    None => Body::Form(fields),
                };
                let v = self.call("POST", &format!("{TORBOX}/{path}"), BEARER, body).await?;
                Ok(format!("{}/{}", path.split('/').next().unwrap_or(""), id_of(&v["data"][id])?))
            }
            ("realdebrid", Order::Magnet(m)) => {
                let v = self.post(format!("{REAL}/torrents/addMagnet"), vec![("magnet", m)]).await?;
                self.real_select(id_of(&v["id"])?).await
            }
            ("realdebrid", Order::File(SourceKind::Torrent, _, data)) => {
                let v = self.call("PUT", &format!("{REAL}/torrents/addTorrent"), BEARER, Body::Raw(data)).await?;
                self.real_select(id_of(&v["id"])?).await
            }
            ("alldebrid", Order::Magnet(m)) => {
                let v = self.post(format!("{ALL}/v4/magnet/upload"), vec![("magnets[]", m)]).await?;
                self.all_id(&v["data"]["magnets"][0])
            }
            ("alldebrid", Order::File(SourceKind::Torrent, name, data)) => {
                let body = Body::Upload(vec![], "files[]", name, data);
                let v = self.call("POST", &format!("{ALL}/v4/magnet/upload/file"), BEARER, body).await?;
                self.all_id(&v["data"]["files"][0])
            }
            ("premiumize", order) => {
                let body = match order {
                    Order::Magnet(src) | Order::Link(src) => Body::Form(vec![("src", src)]),
                    Order::File(_, name, data) => Body::Upload(
                        vec![("password", password)].into_iter().filter(|f| !f.1.is_empty()).collect(),
                        "file",
                        name,
                        data,
                    ),
                };
                id_of(&self.call("POST", &format!("{PREMIUMIZE}/transfer/create"), BEARER, body).await?["id"])
            }
            ("debridlink", Order::Magnet(m)) => {
                id_of(&self.post(format!("{DLINK}/seedbox/add"), vec![("url", m)]).await?["value"]["id"])
            }
            ("debridlink", Order::File(SourceKind::Torrent, name, data)) => {
                let body = Body::Upload(vec![], "file", name, data);
                id_of(&self.call("POST", &format!("{DLINK}/seedbox/add"), BEARER, body).await?["value"]["id"])
            }
            ("offcloud", Order::Magnet(l) | Order::Link(l)) => {
                let v = self.offcloud("cloud", json!({ "url": l })).await?;
                id_of(&v["requestId"])
            }
            ("deepbrid", Order::Magnet(m)) => {
                let v = self.post(format!("{DEEP}/torrents/add"), vec![("magnet", m)]).await?;
                id_of(if v["id"].is_null() { &v["torrent_id"] } else { &v["id"] })
            }
            ("deepbrid", Order::File(SourceKind::Torrent, name, data)) => {
                let body = Body::Upload(vec![], "torrent_file", name, data);
                let v = self.call("POST", &format!("{DEEP}/torrents/add"), BEARER, body).await?;
                id_of(if v["id"].is_null() { &v["torrent_id"] } else { &v["id"] })
            }
            ("putio", Order::Magnet(url) | Order::Link(url)) => {
                let body = Body::Form(vec![("url", url)]);
                id_of(&self.call("POST", &format!("{PUTIO}/transfers/add"), TOKEN, body).await?["transfer"]["id"])
            }
            ("putio", Order::File(SourceKind::Torrent, name, data)) => {
                let name = if name.ends_with(".torrent") { name } else { name + ".torrent" };
                let body = Body::Upload(vec![], "file", name, data);
                id_of(&self.call("POST", "https://upload.put.io/v2/files/upload", TOKEN, body).await?["transfer"]["id"])
            }
            _ => unsupported(),
        }
    }

    async fn real_select(&self, id: String) -> Result<String> {
        // Nothing starts before files are selected. A magnet may still be
        // looking for its file list, `status` repeats this then.
        let _ = self.post(format!("{REAL}/torrents/selectFiles/{id}"), vec![("files", "all".into())]).await;
        Ok(id)
    }

    fn all_id(&self, entry: &Value) -> Result<String> {
        if let Some(m) = entry.pointer("/error/message").and_then(Value::as_str) {
            return Err(Error::Provider(format!("AllDebrid: {m}")));
        }
        id_of(&entry["id"])
    }

    async fn offcloud(&self, path: &str, body: Value) -> Result<Value> {
        let url = format!("{OFFCLOUD}/{path}?key={}", enc(self.key.trim()));
        self.call("POST", &url, None, Body::Json(body)).await
    }

    /// Progress of one entry, with its files once it is ready.
    pub async fn status(&self, id: &str) -> Result<Remote> {
        match self.provider.id {
            "torbox" => {
                let (kind, id, _) = parts(id);
                let v = self.get(format!("{TORBOX}/{kind}/mylist?bypass_cache=true&id={id}")).await?;
                // One entry, or a list with one entry.
                let entry = if v["data"].is_array() {
                    list(&v["data"]).iter().find(|e| text(&e["id"]) == id).cloned().unwrap_or(Value::Null)
                } else {
                    v["data"].clone()
                };
                if entry.is_null() {
                    return Err(Error::Provider("TorBox: the download is gone".into()));
                }
                Ok(torbox(kind, &entry))
            }
            "realdebrid" => {
                let v = self.get(format!("{REAL}/torrents/info/{id}")).await?;
                if v["status"] == "waiting_files_selection" {
                    self.post(format!("{REAL}/torrents/selectFiles/{id}"), vec![("files", "all".into())]).await?;
                }
                Ok(real(&v))
            }
            "alldebrid" => {
                let v = self.post(format!("{ALL}/v4.1/magnet/status"), vec![("id", id.into())]).await?;
                let m = &v["data"]["magnets"];
                let mut r = all(if m.is_array() { &m[0] } else { m });
                r.id = id.into();
                if r.ready {
                    let v = self.post(format!("{ALL}/v4/magnet/files"), vec![("id[]", id.into())]).await?;
                    all_files(&v["data"]["magnets"][0]["files"], "", &mut r.files);
                }
                Ok(r)
            }
            "premiumize" => {
                let v = self.get(format!("{PREMIUMIZE}/transfer/list")).await?;
                let t = list(&v["transfers"]).iter().find(|t| text(&t["id"]) == id);
                let mut r = premiumize(t.ok_or_else(|| Error::Provider("Premiumize.me: the transfer is gone".into()))?);
                if r.ready {
                    let t = t.unwrap_or(&Value::Null);
                    if let Some(file) = t["file_id"].as_str() {
                        let f = self.get(format!("{PREMIUMIZE}/item/details?id={}", enc(file))).await?;
                        r.files.push(RemoteFile {
                            path: text(&f["name"]),
                            size: size(&f["size"]),
                            reference: format!("item/{file}"),
                        });
                    } else if let Some(folder) = t["folder_id"].as_str() {
                        self.premiumize_folder(folder, &mut r.files).await?;
                    }
                    r.size = r.files.iter().map(|f| f.size).sum();
                }
                Ok(r)
            }
            "debridlink" => {
                let v = self.get(format!("{DLINK}/seedbox/list?ids={id}")).await?;
                Ok(dlink(list(&v["value"]).first().ok_or_else(|| Error::Provider("Debrid-Link: the torrent is gone".into()))?))
            }
            "offcloud" => {
                let v = self.offcloud("cloud/status", json!({ "requestId": id })).await?;
                let s = if v["requests"].is_object() {
                    &v["requests"]
                } else if v["status"].is_object() {
                    &v["status"]
                } else {
                    &v
                };
                let state = s["status"].as_str().unwrap_or("");
                let mut r = Remote {
                    id: id.into(),
                    name: text(&s["fileName"]),
                    size: size(&s["fileSize"]),
                    ready: state == "downloaded",
                    failed: matches!(state, "error" | "canceled"),
                    ..Remote::default()
                };
                let done = size(&s["info"]["amount"]).max(size(&s["amount"]));
                r.progress = if r.ready { 1.0 } else { done as f64 / r.size.max(1) as f64 };
                if r.ready {
                    let url = format!("{OFFCLOUD}/cloud/explore/{id}?key={}", enc(self.key.trim()));
                    // A single file cannot be explored.
                    let links = self.call("GET", &url, None, Body::None).await.unwrap_or(Value::Null);
                    let mut urls: Vec<String> = list(&links).iter().map(text).collect();
                    if urls.is_empty() {
                        let request = if s["url"].is_string() { text(&s["url"]) } else { String::new() };
                        urls.push(request);
                    }
                    for (i, u) in urls.iter().enumerate() {
                        let name =
                            Url::parse(u).ok().and_then(|u| crate::file::name_from_url(&u)).unwrap_or_else(|| r.name.clone());
                        let only = urls.len() == 1;
                        r.files.push(RemoteFile {
                            path: name,
                            size: if only { r.size } else { 0 },
                            reference: format!("{id}/{i}"),
                        });
                    }
                }
                Ok(r)
            }
            "deepbrid" => Ok(deep(&self.get(format!("{DEEP}/torrents/info?id={id}")).await?)),
            "putio" => {
                let v = self.call("GET", &format!("{PUTIO}/transfers/{id}"), TOKEN, Body::None).await?;
                let mut r = putio(&v["transfer"]);
                if r.ready {
                    self.putio_files(&text(&v["transfer"]["file_id"]), "", 0, &mut r.files).await?;
                }
                Ok(r)
            }
            _ => unsupported(),
        }
    }

    async fn premiumize_folder(&self, folder: &str, out: &mut Vec<RemoteFile>) -> Result<()> {
        // Folder and the path in front of its contents.
        let mut open = vec![(folder.to_owned(), String::new())];
        while let Some((id, path)) = open.pop() {
            let v = self.get(format!("{PREMIUMIZE}/folder/list?id={}", enc(&id))).await?;
            for e in list(&v["content"]) {
                let name = format!("{path}{}", text(&e["name"]));
                if e["type"] == "folder" {
                    open.push((text(&e["id"]), name + "/"));
                } else {
                    out.push(RemoteFile { path: name, size: size(&e["size"]), reference: format!("item/{}", text(&e["id"])) });
                }
            }
            if out.len() + open.len() > 20_000 {
                return Err(unexpected());
            }
        }
        Ok(())
    }

    async fn putio_files(&self, id: &str, path: &str, depth: u32, out: &mut Vec<RemoteFile>) -> Result<()> {
        if depth > 20 || out.len() > 20_000 {
            return Err(unexpected());
        }
        let v = self.call("GET", &format!("{PUTIO}/files/list?parent_id={}&per_page=1000", enc(id)), TOKEN, Body::None).await?;
        let parent = &v["parent"];
        if parent["file_type"] != "FOLDER" {
            out.push(RemoteFile {
                path: format!("{path}{}", text(&parent["name"])),
                size: size(&parent["size"]),
                reference: id.into(),
            });
            return Ok(());
        }
        for f in list(&v["files"]) {
            let name = format!("{path}{}", text(&f["name"]));
            if f["file_type"] == "FOLDER" {
                Box::pin(self.putio_files(&text(&f["id"]), &(name + "/"), depth + 1, out)).await?;
            } else {
                out.push(RemoteFile { path: name, size: size(&f["size"]), reference: text(&f["id"]) });
            }
        }
        Ok(())
    }

    /// A fresh direct address for a file reference.
    pub async fn link(&self, reference: &str) -> Result<Direct> {
        let none = &Value::Null;
        match self.provider.id {
            "torbox" => {
                let (kind, id, file) = parts(reference);
                let param = match kind {
                    "torrents" => "torrent_id",
                    "usenet" => "usenet_id",
                    _ => "web_id",
                };
                let what = if file == "zip" { "zip_link=true".to_owned() } else { format!("file_id={}", enc(file)) };
                // The key has to be part of this address, so it is only ever
                // built here and never stored.
                let url = format!("{TORBOX}/{kind}/requestdl?token={}&{param}={}&{what}", enc(self.key.trim()), enc(id));
                direct(&self.get(url).await?["data"], none)
            }
            "realdebrid" | "alldebrid" | "deepbrid" => self.unlock(reference, "").await,
            "premiumize" => {
                let v = self.get(format!("{PREMIUMIZE}/item/details?id={}", enc(parts(reference).1))).await?;
                direct(&v["link"], &v["name"])
            }
            "debridlink" => {
                let (torrent, file, _) = parts(reference);
                let v = self.get(format!("{DLINK}/seedbox/list?ids={}", enc(torrent))).await?;
                let files = list(&v["value"][0]["files"]);
                let f = files.iter().find(|f| text(&f["id"]) == file).ok_or(Error::Status(404))?;
                direct(&f["downloadUrl"], &f["name"])
            }
            "offcloud" => {
                let (id, index, _) = parts(reference);
                let url = format!("{OFFCLOUD}/cloud/explore/{}?key={}", enc(id), enc(self.key.trim()));
                let links = self.call("GET", &url, None, Body::None).await.unwrap_or(Value::Null);
                if let Some(link) = list(&links).get(index.parse::<usize>().unwrap_or(0)) {
                    return direct(link, none);
                }
                let v = self.offcloud("cloud/status", json!({ "requestId": id })).await?;
                let s = if v["requests"].is_object() { &v["requests"] } else { &v };
                direct(&s["url"], &s["fileName"])
            }
            "putio" => {
                direct(&self.call("GET", &format!("{PUTIO}/files/{}/url", enc(reference)), TOKEN, Body::None).await?["url"], none)
            }
            _ => unsupported(),
        }
    }

    /// Turns the link of a file host into a direct one.
    pub async fn unlock(&self, link: &str, password: &str) -> Result<Direct> {
        let form = |key: &'static str, pass: &'static str| {
            let mut f = vec![(key, link.to_owned())];
            if !password.is_empty() {
                f.push((pass, password.to_owned()));
            }
            f
        };
        match self.provider.id {
            "realdebrid" => {
                let v = self.post(format!("{REAL}/unrestrict/link"), form("link", "password")).await?;
                direct(&v["download"], &v["filename"])
            }
            "alldebrid" => {
                let v = self.post(format!("{ALL}/v4/link/unlock"), form("link", "password")).await?;
                let d = &v["data"];
                let mut link = d["link"].clone();
                if !d["delayed"].is_null() && link.as_str().is_none_or(str::is_empty) {
                    let id = text(&d["delayed"]);
                    for _ in 0..60 {
                        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                        let v = self.post(format!("{ALL}/v4/link/delayed"), vec![("id", id.clone())]).await?;
                        match number(&v["data"]["status"]) as i64 {
                            2 => {
                                link = v["data"]["link"].clone();
                                break;
                            }
                            3 => return Err(Error::Provider("AllDebrid: the link could not be generated".into())),
                            _ => {}
                        }
                    }
                }
                direct(&link, &d["filename"])
            }
            "premiumize" => {
                let v = self.post(format!("{PREMIUMIZE}/transfer/directdl"), form("src", "password")).await?;
                let first = v["content"].get(0).unwrap_or(&v);
                let url = if first["link"].is_string() { &first["link"] } else { &v["location"] };
                let name = first["path"].as_str().and_then(|p| p.rsplit('/').next()).map_or(Value::Null, Value::from);
                direct(url, &name)
            }
            "debridlink" => {
                let v = self.post(format!("{DLINK}/downloader/add"), form("url", "password")).await?;
                let d = if v["value"].is_array() { &v["value"][0] } else { &v["value"] };
                direct(&d["downloadUrl"], &d["name"])
            }
            "offcloud" => {
                let v = self.offcloud("instant", json!({ "url": link })).await?;
                direct(&v["url"], &v["fileName"])
            }
            "deepbrid" => {
                let v = self.post(format!("{DEEP}/generate/link"), form("link", "pass")).await?;
                direct(&v["link"], &v["filename"])
            }
            "onefichier" => {
                let mut body = json!({ "url": link });
                if !password.is_empty() {
                    body["pass"] = password.into();
                }
                let v = self.call("POST", &format!("{FICHIER}/download/get_token.cgi"), BEARER, Body::Json(body)).await?;
                direct(&v["url"], &Value::Null)
            }
            _ => unsupported(),
        }
    }

    /// File hosts whose links the service can open.
    pub async fn hosts(&self) -> Result<Vec<String>> {
        let url = match self.provider.id {
            "realdebrid" => format!("{REAL}/hosts/domains"),
            "alldebrid" => format!("{ALL}/v4/hosts/domains"),
            "premiumize" => format!("{PREMIUMIZE}/services/list"),
            "debridlink" => format!("{DLINK}/downloader/domains"),
            "deepbrid" => format!("{DEEP}/hosts"),
            "onefichier" => return Ok(vec!["1fichier.com".into()]),
            _ => return Ok(Vec::new()),
        };
        let mut out = Vec::new();
        domains(&self.get(url).await?, &mut out);
        out.sort();
        out.dedup();
        Ok(out)
    }

    /// Everything that is stored there, without the files of each entry where
    /// that would need further requests.
    pub async fn library(&self) -> Result<Vec<Remote>> {
        Ok(match self.provider.id {
            "torbox" => {
                let mut out = Vec::new();
                for kind in ["torrents", "usenet", "webdl"] {
                    let v = self.get(format!("{TORBOX}/{kind}/mylist?bypass_cache=true")).await?;
                    out.extend(list(&v["data"]).iter().map(|e| torbox(kind, e)));
                }
                for kind in ["torrent", "usenet", "webdl"] {
                    // Not every plan has a queue.
                    let Ok(v) = self.get(format!("{TORBOX}/queued/getqueued?bypass_cache=true&type={kind}")).await else { break };
                    out.extend(list(&v["data"]).iter().map(|e| Remote {
                        id: format!("queued/{}", text(&e["id"])),
                        name: e["name_override"].as_str().unwrap_or(e["name"].as_str().unwrap_or("")).into(),
                        queued: true,
                        ..Remote::default()
                    }));
                }
                out
            }
            "realdebrid" => list(&self.get(format!("{REAL}/torrents?limit=100")).await?).iter().map(real).collect(),
            "alldebrid" => {
                let v = self.post(format!("{ALL}/v4.1/magnet/status"), vec![]).await?;
                list(&v["data"]["magnets"]).iter().map(all).collect()
            }
            "premiumize" => {
                list(&self.get(format!("{PREMIUMIZE}/transfer/list")).await?["transfers"]).iter().map(premiumize).collect()
            }
            "debridlink" => {
                list(&self.get(format!("{DLINK}/seedbox/list?perPage=100")).await?["value"]).iter().map(dlink).collect()
            }
            "deepbrid" => {
                match self.get(format!("{DEEP}/torrents/info")).await {
                    Ok(v) => v.as_object().into_iter().flatten().filter(|(_, t)| t.is_object()).map(|(_, t)| deep(t)).collect(),
                    // This is how an empty list looks.
                    Err(Error::Provider(m)) if m.ends_with("No data") => Vec::new(),
                    Err(e) => return Err(e),
                }
            }
            "putio" => {
                let v = self.call("GET", &format!("{PUTIO}/transfers/list"), TOKEN, Body::None).await?;
                list(&v["transfers"]).iter().map(putio).collect()
            }
            _ => return unsupported(),
        })
    }

    pub async fn delete(&self, id: &str) -> Result<()> {
        match self.provider.id {
            "torbox" => {
                let (kind, id, _) = parts(id);
                let (path, key) = match kind {
                    "queued" => ("queued/controlqueued", "queued_id"),
                    "torrents" => ("torrents/controltorrent", "torrent_id"),
                    "usenet" => ("usenet/controlusenetdownload", "usenet_id"),
                    _ => ("webdl/controlwebdownload", "webdl_id"),
                };
                let number: u64 = id.parse().map_err(|_| unexpected())?;
                let body = Body::Json(json!({ key: number, "operation": "delete" }));
                self.call("POST", &format!("{TORBOX}/{path}"), BEARER, body).await
            }
            "realdebrid" => self.call("DELETE", &format!("{REAL}/torrents/delete/{}", enc(id)), BEARER, Body::None).await,
            "alldebrid" => self.post(format!("{ALL}/v4/magnet/delete"), vec![("id", id.into())]).await,
            "premiumize" => self.post(format!("{PREMIUMIZE}/transfer/delete"), vec![("id", id.into())]).await,
            "debridlink" => self.call("DELETE", &format!("{DLINK}/seedbox/{}/remove", enc(id)), BEARER, Body::None).await,
            "deepbrid" => self.call("DELETE", &format!("{DEEP}/torrents/delete/{}", enc(id)), BEARER, Body::None).await,
            "putio" => {
                let body = Body::Form(vec![("transfer_ids", id.into())]);
                self.call("POST", &format!("{PUTIO}/transfers/remove"), TOKEN, body).await
            }
            _ => unsupported(),
        }
        .map(drop)
    }

    /// Moves an entry to permanent storage and makes sure it arrived there.
    pub async fn airlock(&self, id: &str) -> Result<()> {
        if self.status(id).await?.airlocked {
            return Ok(());
        }
        self.edit(id, None, None, Some(true)).await?;
        if self.status(id).await?.airlocked {
            Ok(())
        } else {
            Err(Error::Provider("TorBox: AirLock could not be turned on".into()))
        }
    }

    /// Changes the name, the tags or whether an entry is kept permanently.
    pub async fn edit(&self, id: &str, name: Option<&str>, tags: Option<&[String]>, airlocked: Option<bool>) -> Result<()> {
        if self.provider.id != "torbox" {
            return unsupported();
        }
        let (kind, number, _) = parts(id);
        let n: u64 = number.parse().map_err(|_| unexpected())?;
        let v = self.get(format!("{TORBOX}/{kind}/mylist?bypass_cache=true&id={n}")).await?;
        let e = if v["data"].is_array() { &v["data"][0] } else { &v["data"] };
        let (path, key) = match kind {
            "torrents" => ("torrents/edittorrent", "torrent_id"),
            "usenet" => ("usenet/editusenetdownload", "usenet_download_id"),
            _ => ("webdl/editwebdownload", "webdl_id"),
        };
        // The call replaces all of these fields, so send the current values.
        let keep = |v: &Value| if v.is_array() { v.clone() } else { json!([]) };
        let body = json!({
            key: n,
            "name": name.map_or(e["name"].clone(), Value::from),
            "tags": tags.map_or(keep(&e["tags"]), |t| json!(t)),
            "alternative_hashes": keep(&e["alternative_hashes"]),
            "airlocked": airlocked.unwrap_or(e["airlocked"] == true),
        });
        self.call("PUT", &format!("{TORBOX}/{path}"), BEARER, Body::Json(body)).await.map(drop)
    }

    /// `reannounce` and `resume` for torrents, `start` for the queue.
    pub async fn control(&self, id: &str, operation: &str) -> Result<()> {
        let (kind, number, _) = parts(id);
        let n: u64 = number.parse().map_err(|_| unexpected())?;
        let (path, key) = match (self.provider.id, kind, operation) {
            ("torbox", "torrents", "reannounce" | "resume") => ("torrents/controltorrent", "torrent_id"),
            ("torbox", "queued", "start") => ("queued/controlqueued", "queued_id"),
            _ => return unsupported(),
        };
        let body = Body::Json(json!({ key: n, "operation": operation }));
        self.call("POST", &format!("{TORBOX}/{path}"), BEARER, body).await.map(drop)
    }

    pub async fn magnet(&self, id: &str) -> Result<String> {
        let ("torbox", ("torrents", n, _)) = (self.provider.id, parts(id)) else { return unsupported() };
        let v = self.get(format!("{TORBOX}/torrents/exportdata?torrent_id={}&type=magnet", enc(n))).await?;
        v["data"].as_str().filter(|m| m.starts_with("magnet:")).map(str::to_owned).ok_or_else(unexpected)
    }

    /// Whether the service has a torrent already, so that it is there at once.
    pub async fn cached(&self, hash: &str) -> Result<bool> {
        match self.lookup(Some(hash), None).await? {
            CacheState::Unknown => unsupported(),
            state => Ok(state == CacheState::Cached),
        }
    }

    /// Asks about an order without handing it over.
    pub async fn availability(&self, order: &Order) -> Result<CacheState> {
        let (hash, link) = match order {
            Order::Magnet(m) => (crate::torrent::info_hash(m).ok(), Some(m.clone())),
            Order::File(SourceKind::Torrent, _, data) => {
                let hash = crate::torrent::Torrent::parse(data)?.hash;
                (Some(hash.clone()), Some(format!("magnet:?xt=urn:btih:{hash}")))
            }
            Order::File(SourceKind::Nzb, ..) => (None, None),
            Order::Link(l) => (None, Some(l.clone())),
        };
        self.lookup(hash.as_deref(), link.as_deref()).await
    }

    /// Only asks the services that document such a call, and takes anything
    /// unexpected as "cannot say".
    async fn lookup(&self, hash: Option<&str>, link: Option<&str>) -> Result<CacheState> {
        let known = |yes: bool| if yes { CacheState::Cached } else { CacheState::Missing };
        Ok(match (self.provider.id, hash, link) {
            ("torbox", Some(hash), _) => {
                let v = self.get(format!("{TORBOX}/torrents/checkcached?format=object&hash={}", enc(hash))).await?;
                match &v["data"] {
                    _ if v["success"] != true => CacheState::Unknown,
                    Value::Object(o) => known(!o.is_empty()),
                    Value::Null => CacheState::Missing,
                    _ => CacheState::Unknown,
                }
            }
            ("premiumize", _, Some(link)) => {
                let v = self.post(format!("{PREMIUMIZE}/cache/check"), vec![("items[]", link.into())]).await?;
                match v["response"][0].as_bool() {
                    Some(yes) if v["status"] == "success" => known(yes),
                    _ => CacheState::Unknown,
                }
            }
            ("offcloud", Some(hash), _) => {
                let v = self.offcloud("cache", json!({ "hashes": [hash] })).await?;
                match v["cachedItems"].as_array() {
                    Some(list) => known(list.iter().any(|h| h.as_str().is_some_and(|h| h.eq_ignore_ascii_case(hash)))),
                    None => CacheState::Unknown,
                }
            }
            _ => CacheState::Unknown,
        })
    }

    // ---- feeds ----------------------------------------------------------------

    pub async fn feeds(&self) -> Result<Vec<Feed>> {
        if self.provider.id != "torbox" {
            return unsupported();
        }
        let v = self.get(format!("{TORBOX}/rss/getfeeds")).await?;
        let feed = |f: &Value| Feed {
            id: text(&f["id"]),
            name: text(&f["name"]),
            url: text(&f["url"]),
            kind: text(&f["type"]),
            minutes: size(&f["scan_interval"]),
            paused: ["status", "state"].iter().any(|k| f[*k].as_str().is_some_and(|s| s.eq_ignore_ascii_case("paused"))),
        };
        Ok(list(&v["data"]).iter().map(feed).collect())
    }

    pub async fn add_feed(&self, f: &Feed) -> Result<()> {
        let ("torbox", Ok(url)) = (self.provider.id, crate::http::parse_url(&f.url)) else { return Err(Error::InvalidUrl) };
        let body = json!({ "url": url.as_str(), "name": f.name, "rss_type": f.kind, "scan_interval": f.minutes.max(10) });
        self.call("POST", &format!("{TORBOX}/rss/addrss"), BEARER, Body::Json(body)).await.map(drop)
    }

    pub async fn control_feed(&self, id: &str, operation: &str) -> Result<()> {
        if self.provider.id != "torbox" || !["update", "delete", "pause", "resume"].contains(&operation) {
            return unsupported();
        }
        let n: u64 = id.parse().map_err(|_| unexpected())?;
        let body = Body::Json(json!({ "rss_feed_id": n, "operation": operation }));
        self.call("POST", &format!("{TORBOX}/rss/controlrss"), BEARER, body).await.map(drop)
    }

    // ---- playing --------------------------------------------------------------

    /// A version of a video that plays while it loads, converted by the
    /// service if it can do that.
    pub async fn play(&self, reference: &str, wish: &StreamWish) -> Result<Playable> {
        let plain = |url| Playable { url, audios: Vec::new(), subtitles: Vec::new() };
        if wish.original {
            return self.link(reference).await.map(|d| plain(d.url));
        }
        match self.provider.id {
            "torbox" => {
                let (kind, id, file) = parts(reference);
                let kind = match kind {
                    "torrents" => "torrent",
                    "usenet" => "usenet",
                    _ => "webdownload",
                };
                let index = |n: Option<u32>| n.map_or("null".to_owned(), |n| n.to_string());
                let url = format!(
                    "{TORBOX}/stream/createstream?id={}&file_id={}&type={kind}&chosen_subtitle_index={}&chosen_audio_index={}&chosen_resolution_index={}&scrobbling_enabled=false",
                    enc(id), enc(file), index(wish.subtitle), wish.audio.unwrap_or(0), index(wish.quality),
                );
                let v = self.get(url).await?;
                let label = |t: &Value| {
                    let l = [&t["title"], &t["language_full"], &t["language"], &t["codec"]];
                    l.iter().find_map(|v| v.as_str().filter(|s| !s.is_empty())).unwrap_or("?").chars().take(60).collect()
                };
                let m = &v["data"]["metadata"];
                Ok(Playable {
                    url: direct(&v["data"]["hls_url"], &Value::Null)?.url,
                    audios: list(&m["audios"]).iter().map(label).collect(),
                    subtitles: list(&m["subtitles"]).iter().map(label).collect(),
                })
            }
            "realdebrid" => {
                let v = self.post(format!("{REAL}/unrestrict/link"), vec![("link", reference.into())]).await?;
                let t = self.get(format!("{REAL}/streaming/transcode/{}", enc(&text(&v["id"])))).await?;
                direct(&t["apple"]["full"], &Value::Null).map(|d| plain(d.url))
            }
            "premiumize" => {
                let v = self.get(format!("{PREMIUMIZE}/item/details?id={}", enc(parts(reference).1))).await?;
                direct(&v["stream_link"], &Value::Null).map(|d| plain(d.url))
            }
            _ => self.link(reference).await.map(|d| plain(d.url)),
        }
    }

    // ---- sign-in with a code (TorBox) -----------------------------------------

    pub async fn sign_in(&self) -> Result<SignIn> {
        let v = self.call("GET", &format!("{TORBOX}/user/auth/device/start?app=Downdraft"), None, Body::None).await?;
        let d = &v["data"];
        let url = d["friendly_verification_url"].as_str().or(d["verification_url"].as_str()).ok_or_else(unexpected)?;
        // This is opened in the user's browser.
        let url = Url::parse(url).ok().filter(|u| u.scheme() == "https").ok_or_else(unexpected)?;
        Ok(SignIn {
            device_code: text(&d["device_code"]),
            code: text(&d["code"]),
            url: url.into(),
            interval: size(&d["interval"]).clamp(3, 30),
        })
    }

    /// `None` until the user has confirmed.
    pub async fn finish_sign_in(&self, device_code: &str) -> Result<Option<String>> {
        let body = Body::Json(json!({ "device_code": device_code }));
        match self.call("POST", &format!("{TORBOX}/user/auth/device/token"), None, body).await {
            Ok(v) => Ok(v["data"]["access_token"].as_str().filter(|t| !t.is_empty()).map(str::to_owned)),
            Err(Error::Provider(_) | Error::Status(400..=499)) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

/// Collects host names, wherever a service puts them in its answer.
fn domains(v: &Value, out: &mut Vec<String>) {
    let mut push = |s: &str| {
        let s = s.trim().trim_start_matches("www.").to_ascii_lowercase();
        let label = |l: &str| !l.is_empty() && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        let tld = s.rsplit('.').next().unwrap_or("");
        if s.contains('.') && s.split('.').all(label) && tld.len() > 1 && tld.bytes().all(|b| b.is_ascii_alphabetic()) {
            out.push(s);
        }
    };
    match v {
        Value::String(s) => push(s),
        Value::Array(a) => a.iter().for_each(|v| domains(v, out)),
        Value::Object(o) => {
            o.keys().for_each(|k| push(k));
            o.values().for_each(|v| domains(v, out));
        }
        _ => {}
    }
}

fn torbox(kind: &str, e: &Value) -> Remote {
    let id = text(&e["id"]);
    let ready = e["download_present"] == true;
    let state = e["download_state"].as_str().unwrap_or("").to_ascii_lowercase();
    Remote {
        name: text(&e["name"]),
        size: size(&e["size"]),
        progress: if ready { 1.0 } else { number(&e["progress"]) },
        speed: size(&e["download_speed"]),
        ready,
        failed: !ready && (state.starts_with("failed") || state.starts_with("error")),
        airlocked: e["airlocked"] == true,
        queued: false,
        tags: list(&e["tags"]).iter().map(text).collect(),
        state: text(&e["download_state"]).chars().take(60).collect(),
        files: list(&e["files"])
            .iter()
            .map(|f| RemoteFile {
                path: text(&f["name"]),
                size: size(&f["size"]),
                reference: format!("{kind}/{id}/{}", text(&f["id"])),
            })
            .collect(),
        id: format!("{kind}/{id}"),
    }
}

fn real(v: &Value) -> Remote {
    let status = v["status"].as_str().unwrap_or("");
    let links = list(&v["links"]);
    let chosen: Vec<&Value> = list(&v["files"]).iter().filter(|f| number(&f["selected"]) == 1.0).collect();
    // Many small files are delivered as one archive; then the counts differ.
    let match_up = chosen.len() == links.len();
    Remote {
        id: text(&v["id"]),
        name: text(&v["filename"]),
        size: size(&v["bytes"]),
        progress: number(&v["progress"]) / 100.0,
        speed: size(&v["speed"]),
        ready: status == "downloaded",
        failed: matches!(status, "magnet_error" | "error" | "virus" | "dead"),
        files: links
            .iter()
            .enumerate()
            .map(|(i, l)| RemoteFile {
                path: if match_up { text(&chosen[i]["path"]) } else { String::new() },
                size: if match_up { size(&chosen[i]["bytes"]) } else { 0 },
                reference: text(l),
            })
            .collect(),
        ..Remote::default()
    }
}

fn all(m: &Value) -> Remote {
    let code = m["statusCode"].as_i64().unwrap_or(0);
    let total = size(&m["size"]);
    Remote {
        id: text(&m["id"]),
        name: text(&m["filename"]),
        size: total,
        progress: if code == 4 { 1.0 } else { number(&m["downloaded"]) / total.max(1) as f64 },
        speed: size(&m["downloadSpeed"]),
        ready: code == 4,
        failed: code >= 5,
        ..Remote::default()
    }
}

/// Files are a tree: `{n, s, l}` or `{n, e: [...]}`.
fn all_files(entries: &Value, path: &str, out: &mut Vec<RemoteFile>) {
    for e in list(entries) {
        let name = format!("{path}{}", text(&e["n"]));
        if e["e"].is_array() && path.len() < 4000 {
            all_files(&e["e"], &(name + "/"), out);
        } else if e["l"].is_string() {
            out.push(RemoteFile { path: name, size: size(&e["s"]), reference: text(&e["l"]) });
        }
    }
}

fn premiumize(t: &Value) -> Remote {
    let status = t["status"].as_str().unwrap_or("");
    Remote {
        id: text(&t["id"]),
        name: text(&t["name"]),
        progress: number(&t["progress"]),
        ready: matches!(status, "finished" | "seeding"),
        failed: status == "error",
        ..Remote::default()
    }
}

fn dlink(t: &Value) -> Remote {
    let id = text(&t["id"]);
    let percent = number(&t["downloadPercent"]);
    let files = list(&t["files"]);
    Remote {
        name: text(&t["name"]),
        size: size(&t["totalSize"]),
        progress: percent / 100.0,
        speed: size(&t["downloadSpeed"]),
        ready: percent >= 100.0 && !files.is_empty() && files.iter().all(|f| number(&f["downloadPercent"]) >= 100.0),
        files: files
            .iter()
            .map(|f| RemoteFile { path: text(&f["name"]), size: size(&f["size"]), reference: format!("{id}/{}", text(&f["id"])) })
            .collect(),
        id,
        ..Remote::default()
    }
}

fn deep(t: &Value) -> Remote {
    let status = t["status"].as_str().unwrap_or("");
    Remote {
        id: text(&t["id"]),
        name: text(&t["filename"]),
        progress: number(&t["progress"]) / 100.0,
        speed: (number(&t["speed"]) * 1024.0 * 1024.0) as u64,
        ready: status == "downloaded",
        failed: matches!(status, "error" | "dead" | "magnet_error" | "virus"),
        files: list(&t["links"]).iter().map(|l| RemoteFile { reference: text(l), ..RemoteFile::default() }).collect(),
        ..Remote::default()
    }
}

fn putio(t: &Value) -> Remote {
    let status = t["status"].as_str().unwrap_or("");
    Remote {
        id: text(&t["id"]),
        name: text(&t["name"]),
        size: size(&t["size"]),
        progress: number(&t["percent_done"]) / 100.0,
        speed: size(&t["down_speed"]),
        ready: matches!(status, "COMPLETED" | "SEEDING" | "PREPARING_SEED") && !t["file_id"].is_null(),
        failed: status == "ERROR",
        ..Remote::default()
    }
}
