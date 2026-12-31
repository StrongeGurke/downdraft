//! Torznab, Newznab and ordinary RSS feeds.

use super::{size, Clients, Release, Topic};
use crate::{
    model::{Indexer, IndexerKind},
    Error, Result,
};
use quick_xml::{events::Event, Reader};
use url::Url;

pub async fn search(clients: &Clients, i: &Indexer, mut url: Url, key: &str, query: &str, topic: Topic) -> Result<Vec<Release>> {
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("t", "search").append_pair("q", query).append_pair("extended", "1").append_pair("limit", "200");
        if let Some(n) = topic.number() {
            q.append_pair("cat", &n.to_string());
        }
        if !key.is_empty() {
            q.append_pair("apikey", key.trim());
        }
    }
    parse(&clients.text(&url, None).await?, i.kind == IndexerKind::Newznab)
}

pub async fn test(clients: &Clients, mut url: Url, key: &str) -> Result<()> {
    // Capabilities are often public, so only a search proves the key.
    url.query_pairs_mut()
        .append_pair("t", "search")
        .append_pair("q", "test")
        .append_pair("limit", "1")
        .append_pair("apikey", key.trim());
    parse(&clients.text(&url, None).await?, false).map(drop)
}

pub fn parse(bytes: &[u8], usenet: bool) -> Result<Vec<Release>> {
    let text = String::from_utf8_lossy(bytes);
    let bad = || Error::Provider("this address does not answer with a feed".into());
    let mut reader = Reader::from_str(&text);
    reader.config_mut().expand_empty_elements = true;
    reader.config_mut().check_end_names = false;
    let (mut out, mut item, mut value, mut seen) = (Vec::new(), None::<Release>, String::new(), false);
    loop {
        match reader.read_event().map_err(|_| bad())? {
            Event::Start(e) => {
                value.clear();
                let attr = |name: &str| {
                    let a = e.try_get_attribute(name).ok().flatten()?;
                    Some(a.normalized_value(quick_xml::XmlVersion::Implicit1_0).ok()?.into_owned())
                };
                match e.local_name().as_ref() {
                    "rss" | "feed" | "channel" => seen = true,
                    "item" | "entry" => item = Some(Release { usenet, ..Release::default() }),
                    "error" if !seen => {
                        let text = attr("description").unwrap_or_else(|| "the source refused the request".into());
                        return Err(match attr("code").as_deref() {
                            Some("100" | "101" | "102") => Error::Status(401),
                            _ => Error::Provider(text.chars().filter(|c| !c.is_control()).take(300).collect()),
                        });
                    }
                    "enclosure" => {
                        if let Some(i) = &mut item {
                            i.link = attr("url").unwrap_or_default();
                            i.usenet |= attr("type").is_some_and(|t| t.contains("nzb"));
                            i.size = i.size.or(attr("length").and_then(|l| l.parse().ok()).filter(|&s| s > 0));
                        }
                    }
                    "link" if attr("href").is_some() => {
                        if let Some(i) = &mut item {
                            i.page = attr("href").unwrap_or_default();
                        }
                    }
                    "attr" => {
                        if let (Some(i), Some(name), Some(v)) = (&mut item, attr("name"), attr("value")) {
                            let number = || v.parse::<u32>().ok();
                            match name.as_str() {
                                "seeders" => i.seeders = number(),
                                // All participants, including the seeders.
                                "peers" => i.leechers = number(),
                                "grabs" => i.grabs = number(),
                                "size" => i.size = v.parse().ok().or(i.size),
                                "magneturl" if i.link.is_empty() => i.link = v,
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
            Event::Text(t) => value.push_str(&t.xml10_content()),
            Event::CData(t) => value.push_str(&t.xml10_content()),
            Event::GeneralRef(r) => {
                value.push_str(quick_xml::escape::resolve_predefined_entity(&r.xml10_content()).unwrap_or(""));
                if let Ok(Some(c)) = r.resolve_char_ref() {
                    value.push(c);
                }
            }
            Event::End(e) => {
                let name = e.local_name();
                if matches!(name.as_ref(), "item" | "entry") {
                    if let Some(mut i) = item.take() {
                        if i.link.is_empty() {
                            i.link = std::mem::take(&mut i.page);
                        }
                        i.leechers = i.leechers.map(|p| p.saturating_sub(i.seeders.unwrap_or(0)));
                        out.push(i);
                    }
                } else if let Some(i) = &mut item {
                    let v = value.trim();
                    match name.as_ref() {
                        "title" => i.title = v.to_owned(),
                        "link" if !v.is_empty() => i.page = v.to_owned(),
                        "comments" if !v.is_empty() => i.source = String::new(),
                        "size" => i.size = i.size.or(size(v)),
                        "pubDate" | "published" => i.published = date(v),
                        _ => {}
                    }
                }
                value.clear();
            }
            Event::Eof => break,
            _ => {}
        }
        if out.len() >= super::MAX_RESULTS {
            break;
        }
    }
    if seen {
        Ok(out)
    } else {
        Err(bad())
    }
}

/// `Sat, 14 Mar 2026 10:00:00 +0000` becomes `2026-03-14`.
fn date(text: &str) -> String {
    match chrono::DateTime::parse_from_rfc2822(text).or(chrono::DateTime::parse_from_rfc3339(text)) {
        Ok(d) => d.format("%Y-%m-%d").to_string(),
        Err(_) => text.chars().take(25).collect(),
    }
}

#[cfg(test)]
mod hostile {
    use super::*;

    #[test]
    fn damaged_input_never_panics() {
        let sample = br#"<?xml version="1.0"?><rss xmlns:torznab="x"><channel><item><title>A</title><link>https://x.example/a.torrent</link><size>5</size><pubDate>Mon, 01 Jan 2026 00:00:00 +0000</pubDate><enclosure url="magnet:?xt=urn:btih:abc" length="5"/><torznab:attr name="seeders" value="3"/></item></channel></rss>"#;
        crate::mangle::mangle(sample, |x| {
            let _ = parse(x, false);
        });
    }
}
