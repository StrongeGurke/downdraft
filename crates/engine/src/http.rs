use crate::{
    file,
    model::{Item, Secrets, Settings},
    Error, Result,
};
use reqwest::{header::*, Client, Response, StatusCode};
use std::time::Duration;
use url::Url;

/// Everything needed to repeat a request for one download.
#[derive(Debug, Clone)]
pub struct Spec {
    pub url: Url,
    pub referer: Option<String>,
    pub user_agent: String,
    pub secrets: Secrets,
}

impl Spec {
    /// Placeholder for downloads that do not use HTTP themselves.
    pub fn none() -> Self {
        let url = Url::parse("about:blank").expect("the address is constant");
        Self { url, referer: None, user_agent: String::new(), secrets: Secrets::default() }
    }

    pub fn new(item: &Item, settings: &Settings) -> Result<Self> {
        Ok(Self {
            url: secure(parse_url(&item.url)?, settings)?,
            referer: item.referer.clone().filter(|_| settings.privacy.send_referrer),
            user_agent: item.user_agent.clone().unwrap_or_else(|| settings.user_agent.clone()),
            secrets: item.secrets.clone(),
        })
    }
}

pub fn parse_url(s: &str) -> Result<Url> {
    let url = Url::parse(s.trim()).map_err(|_| Error::InvalidUrl)?;
    (matches!(url.scheme(), "http" | "https") && url.has_host()).then_some(url).ok_or(Error::InvalidUrl)
}

/// With HTTPS-only turned on, plain addresses are upgraded instead of used.
fn secure(mut url: Url, settings: &Settings) -> Result<Url> {
    if settings.privacy.https_only && url.scheme() == "http" {
        // A custom port will not speak TLS as well.
        if url.port().is_some() || url.set_scheme("https").is_err() {
            return Err(Error::Insecure);
        }
    }
    Ok(url)
}

/// Removes parameters that only serve tracking.
pub fn strip_tracking(url: &mut Url) {
    const NAMES: [&str; 14] = [
        "fbclid", "gclid", "gbraid", "wbraid", "dclid", "msclkid", "yclid", "twclid", "ttclid", "igshid", "mc_cid", "mc_eid",
        "_hsenc", "_hsmi",
    ];
    let tracking = |k: &str| k.starts_with("utm_") || NAMES.contains(&k);
    let signed = |k: &str| ["sig", "signature", "token", "hmac", "policy"].iter().any(|s| k.to_ascii_lowercase().ends_with(s));
    // Changing a signed address would invalidate it.
    if url.query_pairs().any(|(k, _)| signed(&k)) || !url.query_pairs().any(|(k, _)| tracking(&k)) {
        return;
    }
    let keep: Vec<&str> = url.query().unwrap_or("").split('&').filter(|p| !tracking(p.split('=').next().unwrap_or(""))).collect();
    let query = keep.join("&");
    url.set_query((!query.is_empty()).then_some(&query));
}

/// `via` is a local proxy that leads along a protected route. Without it the
/// connection is direct or uses the system proxy.
pub fn build_client(settings: &Settings, via: Option<&str>) -> Result<Client> {
    let https_only = settings.privacy.https_only;
    let mut b = Client::builder()
        .http1_only()
        .tcp_nodelay(true)
        .https_only(https_only)
        .connect_timeout(if via.is_some() { Duration::from_secs(60) } else { crate::net::CONNECT_TIMEOUT })
        .read_timeout(Duration::from_secs(if via.is_some() { 60 } else { 30 }))
        .pool_max_idle_per_host(crate::model::MAX_CONNECTIONS as usize)
        // Never send the previous address along, it may contain tokens.
        .referer(false)
        .redirect(reqwest::redirect::Policy::limited(15));
    if let Some(url) = via {
        b = b.no_proxy().proxy(reqwest::Proxy::all(url).map_err(|_| Error::Invalid("invalid proxy address"))?);
    } else if !settings.use_system_proxy {
        b = b.no_proxy();
    }
    Ok(b.build()?)
}

#[derive(Debug, Clone, Copy)]
pub struct Range<'a> {
    pub start: u64,
    /// Exclusive.
    pub end: Option<u64>,
    /// Validator that makes the server send the whole file if it has changed.
    pub if_range: Option<&'a str>,
}

/// Sends a GET request. Credentials only ever go to the host the user entered,
/// even when `url` is a redirect target or a media segment on another host.
pub async fn get(client: &Client, spec: &Spec, url: &Url, range: Option<Range<'_>>) -> Result<Response> {
    let mut req = client.get(url.clone()).header(USER_AGENT, &spec.user_agent).header(ACCEPT, "*/*");
    // Compressed transfers would make byte offsets meaningless.
    req = req.header(ACCEPT_ENCODING, "identity");
    if let Some(r) = &spec.referer {
        req = req.header(REFERER, r);
    }
    if url.origin() == spec.url.origin() {
        let s = &spec.secrets;
        for (k, v) in &s.headers {
            if !["range", "host", "accept-encoding", "content-length", "connection"].contains(&k.to_ascii_lowercase().as_str()) {
                req = req.header(k, v);
            }
        }
        if !s.cookie.is_empty() {
            req = req.header(COOKIE, &s.cookie);
        }
        if !s.username.is_empty() {
            req = req.basic_auth(&s.username, Some(&s.password));
        }
    }
    if let Some(r) = range {
        req = req.header(
            RANGE,
            match r.end {
                Some(end) => format!("bytes={}-{}", r.start, end - 1),
                None => format!("bytes={}-", r.start),
            },
        );
        if let Some(v) = r.if_range {
            req = req.header(IF_RANGE, v);
        }
    }
    let resp = req.send().await?;
    if resp.status().is_success() {
        Ok(resp)
    } else {
        Err(Error::Status(resp.status().as_u16()))
    }
}

/// What the first response reveals about a file.
#[derive(Debug, Clone, Default)]
pub struct Meta {
    pub total: Option<u64>,
    pub resumable: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub name: String,
    pub hls: bool,
    pub content_type: String,
    pub server: String,
    /// A web page instead of a file.
    pub page: bool,
}

impl Meta {
    pub fn read(resp: &Response, original: &Url) -> Self {
        let h = resp.headers();
        let text = |k: HeaderName| h.get(k).and_then(|v| v.to_str().ok()).map(str::to_owned);
        let partial = content_range(resp);
        let content_type = text(CONTENT_TYPE).unwrap_or_default();
        let ext = file::extension_for(&content_type);

        let named = h.get(CONTENT_DISPOSITION).and_then(|v| file::name_from_disposition(v.as_bytes()));
        let from_url = || {
            let candidates = [file::name_from_url(resp.url()), file::name_from_url(original)];
            let has_ext = |n: &String| n.rsplit_once('.').is_some_and(|(_, e)| (1..=8).contains(&e.len()));
            candidates.iter().flatten().find(|n| has_ext(n)).or(candidates.iter().flatten().next()).cloned()
        };
        let mut name =
            file::sanitize(&named.or_else(from_url).unwrap_or_else(|| resp.url().host_str().unwrap_or("download").into()));
        if let (false, Some(ext)) = (name.contains('.') && !name.ends_with('.') && resp.url().host_str() != Some(&name), ext) {
            name = format!("{name}.{ext}");
        }
        Self {
            total: match partial {
                Some((_, total)) => total,
                None => resp.content_length(),
            },
            resumable: partial.is_some_and(|(_, total)| total.is_some()),
            // Weak validators must not be used with If-Range.
            etag: text(ETAG).filter(|e| !e.starts_with("W/")),
            last_modified: text(LAST_MODIFIED),
            server: text(reqwest::header::SERVER).unwrap_or_default().chars().take(80).collect(),
            content_type: content_type.chars().take(120).collect(),
            page: content_type.starts_with("text/html") && h.get(CONTENT_DISPOSITION).is_none(),
            hls: ext == Some("m3u8") || name.to_ascii_lowercase().ends_with(".m3u8"),
            name,
        }
    }
}

/// `(first byte, total size)` of a 206 response.
pub fn content_range(resp: &Response) -> Option<(u64, Option<u64>)> {
    if resp.status() != StatusCode::PARTIAL_CONTENT {
        return None;
    }
    parse_content_range(resp.headers().get(CONTENT_RANGE)?.to_str().ok()?)
}

fn parse_content_range(v: &str) -> Option<(u64, Option<u64>)> {
    let (range, total) = v.trim().strip_prefix("bytes")?.trim_start().split_once('/')?;
    Some((range.split_once('-')?.0.trim().parse().ok()?, total.trim().parse().ok()))
}

/// Requests the file from the beginning, asking for range support on the way.
pub async fn open_start(client: &Client, spec: &Spec) -> Result<Response> {
    let range = Range { start: 0, end: None, if_range: None };
    match get(client, spec, &spec.url, Some(range)).await {
        // Empty files and some picky servers reject any range.
        Err(Error::Status(400 | 416)) => get(client, spec, &spec.url, None).await,
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_range_variants() {
        assert_eq!(parse_content_range("bytes 5-9/10"), Some((5, Some(10))));
        assert_eq!(parse_content_range("bytes 5-9/*"), Some((5, None)));
        assert_eq!(parse_content_range("bytes */10"), None);
    }

    #[test]
    fn https_only_upgrades_or_refuses() {
        let mut s = Settings::default();
        s.privacy.https_only = true;
        let up = |u: &str| secure(Url::parse(u).unwrap(), &s).map(String::from);
        assert_eq!(up("http://x.example/a").unwrap(), "https://x.example/a");
        assert!(matches!(up("http://x.example:8080/a"), Err(Error::Insecure)));
    }

    #[test]
    fn strips_tracking_but_keeps_signed_addresses() {
        let strip = |u: &str| {
            let mut u = Url::parse(u).unwrap();
            strip_tracking(&mut u);
            String::from(u)
        };
        assert_eq!(strip("https://x.example/a?id=1%2B2&utm_source=y&gclid=z&b"), "https://x.example/a?id=1%2B2&b");
        assert_eq!(strip("https://x.example/a?utm_source=y"), "https://x.example/a");
        let signed = "https://x.example/a?utm_source=y&X-Amz-Signature=1";
        assert_eq!(strip(signed), signed);
    }

    #[test]
    fn only_http_urls() {
        assert!(parse_url(" https://x.example/a ").is_ok());
        for bad in ["file:///c:/x", "javascript:alert(1)", "x", "http://"] {
            assert!(parse_url(bad).is_err(), "{bad}");
        }
    }
}
