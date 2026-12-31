//! NZB files: XML lists of the articles a post consists of.

use crate::{file, Error, Result};
use quick_xml::{events::Event, Reader};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Article {
    pub id: String,
    pub bytes: u64,
    pub number: u32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Post {
    /// Best guess from the subject; the articles themselves know better.
    pub name: String,
    pub groups: Vec<String>,
    pub articles: Vec<Article>,
}

impl Post {
    pub fn bytes(&self) -> u64 {
        self.articles.iter().map(|a| a.bytes).sum()
    }

    pub fn is_par2(&self) -> bool {
        self.name.to_ascii_lowercase().ends_with(".par2")
    }

    /// A repair volume, as opposed to the small index file.
    pub fn is_volume(&self) -> bool {
        self.is_par2() && self.name.to_ascii_lowercase().contains(".vol")
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Nzb {
    pub title: Option<String>,
    pub password: Option<String>,
    pub posts: Vec<Post>,
}

const MAX_ARTICLES: usize = 5_000_000;

pub fn parse(bytes: &[u8]) -> Result<Nzb> {
    let bad = || Error::Invalid("this is not a valid NZB file");
    // External entities are not supported by the parser, so none are loaded.
    let source = match std::str::from_utf8(bytes) {
        Ok(s) => s.into(),
        // Old indexers write ISO-8859-1, where every byte is one character.
        Err(_) => std::borrow::Cow::Owned(bytes.iter().map(|&b| char::from(b)).collect::<String>()),
    };
    let mut reader = Reader::from_str(&source);
    let config = reader.config_mut();
    config.expand_empty_elements = true;
    let (mut nzb, mut post, mut article) = (Nzb::default(), None::<Post>, Article::default());
    let (mut text, mut meta, mut count) = (String::new(), String::new(), 0);
    loop {
        match reader.read_event().map_err(|_| bad())? {
            Event::Start(e) => {
                text.clear();
                let attr = |name: &str| {
                    let a = e.try_get_attribute(name).ok().flatten()?;
                    Some(a.normalized_value(quick_xml::XmlVersion::Implicit1_0).ok()?.into_owned())
                };
                match e.local_name().as_ref() {
                    "file" => {
                        post = Some(Post { name: name_from_subject(&attr("subject").unwrap_or_default()), ..Post::default() })
                    }
                    "segment" => {
                        let number = |n: &str| attr(n).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
                        article = Article { id: String::new(), bytes: number("bytes"), number: number("number") as u32 };
                    }
                    "meta" => meta = attr("type").unwrap_or_default().to_ascii_lowercase(),
                    _ => {}
                }
            }
            Event::Text(t) => text.push_str(&t.xml10_content()),
            Event::CData(t) => text.push_str(&t.xml10_content()),
            Event::GeneralRef(r) => {
                text.push_str(quick_xml::escape::resolve_predefined_entity(&r.xml10_content()).unwrap_or(""));
                if let Ok(Some(c)) = r.resolve_char_ref() {
                    text.push(c);
                }
            }
            Event::End(e) => {
                let value = text.trim();
                match e.local_name().as_ref() {
                    "segment" => {
                        // The id is sent to servers and must not carry commands.
                        let id = value.trim_matches(['<', '>']);
                        let clean = !id.is_empty() && id.len() < 250 && id.bytes().all(|b| b.is_ascii_graphic());
                        count += 1;
                        if count > MAX_ARTICLES {
                            return Err(Error::Invalid("the NZB file contains too many articles"));
                        }
                        if let (Some(p), true) = (&mut post, clean) {
                            p.articles.push(Article { id: id.to_owned(), ..std::mem::take(&mut article) });
                        }
                    }
                    "group" => {
                        if let Some(p) = &mut post {
                            p.groups.push(value.to_owned());
                        }
                    }
                    "file" => {
                        if let Some(mut p) = post.take().filter(|p| !p.articles.is_empty()) {
                            p.articles.sort_by_key(|a| a.number);
                            p.articles.dedup_by_key(|a| a.number);
                            nzb.posts.push(p);
                        }
                    }
                    "meta" if !value.is_empty() => match meta.as_str() {
                        "title" | "name" => nzb.title = Some(file::sanitize(value)),
                        "password" => nzb.password = Some(value.to_owned()),
                        _ => {}
                    },
                    _ => {}
                }
                text.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if nzb.posts.is_empty() {
        return Err(bad());
    }
    Ok(nzb)
}

/// Subjects look like `[1/9] - "name.rar" yEnc (1/50)`.
fn name_from_subject(subject: &str) -> String {
    let quoted = subject.split('"').nth(1).filter(|s| !s.trim().is_empty());
    let word = || subject.split_whitespace().find(|w| w.rfind('.').is_some_and(|i| i > 0 && i + 1 < w.len()));
    file::sanitize(quoted.or_else(word).unwrap_or(subject))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_old_encodings_and_survives_hostile_files() {
        let file = |subject: &str| {
            format!("<?xml version=\"1.0\" encoding=\"iso-8859-1\"?><nzb><file subject=\"{subject}\"><segments><segment number=\"1\">a@b</segment></segments></file></nzb>")
        };
        let latin1: Vec<u8> = file("&quot;Gr\u{fc}\u{df}e.txt&quot;").chars().map(|c| c as u8).collect();
        assert_eq!(parse(&latin1).unwrap().posts[0].name, "Gr\u{fc}\u{df}e.txt");

        let start = std::time::Instant::now();
        let attributes: String = (0..50_000).map(|i| format!(" a{i}=\"x\"")).collect();
        let _ = parse(format!("<nzb><file{attributes}/></nzb>").as_bytes());
        let _ = parse("<nzb><a>".repeat(200_000).as_bytes());
        assert!(start.elapsed() < std::time::Duration::from_secs(5), "{:?}", start.elapsed());
    }

    #[test]
    fn reads_posts_and_metadata() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
            <!DOCTYPE nzb PUBLIC "-//newzBin//DTD NZB 1.1//EN" "http://www.newzbin.com/DTD/nzb/nzb-1.1.dtd">
            <nzb xmlns="http://www.newzbin.com/DTD/2003/nzb"><head><meta type="title">My &amp; Post</meta>
            <meta type="password">p&lt;w</meta></head>
            <file poster="a" date="1" subject="[1/2] - &quot;a b.rar&quot; yEnc (1/2)"><groups><group>alt.x</group></groups>
            <segments><segment bytes="20" number="2">two@x</segment><segment bytes="10" number="1">one&amp;1@x</segment></segments></file>
            <file subject="x.vol0+1.par2 (1/1)"><groups/><segments><segment bytes="5" number="1">p@x</segment></segments></file>
            <file subject="empty"><segments/></file></nzb>"#;
        let n = parse(xml).unwrap();
        assert_eq!((n.title.as_deref(), n.password.as_deref()), (Some("My & Post"), Some("p<w")));
        assert_eq!(n.posts.len(), 2);
        assert_eq!((n.posts[0].name.as_str(), n.posts[0].bytes(), n.posts[0].groups.len()), ("a b.rar", 30, 1));
        assert_eq!(n.posts[0].articles.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["one&1@x", "two@x"]);
        assert!(n.posts[1].is_volume());
    }

    #[test]
    fn ignores_ids_with_commands_and_rejects_garbage() {
        let inject = b"<nzb><file subject='a.b'><segments><segment number='1' bytes='1'>a@b&#13;&#10;QUIT</segment></segments></file></nzb>";
        assert!(parse(inject).is_err());
        for bad in [&b""[..], b"<html></html>", b"<nzb><file"] {
            assert!(parse(bad).is_err());
        }
    }
}

#[cfg(test)]
mod hostile {
    use super::*;

    #[test]
    fn damaged_input_never_panics() {
        let sample = br#"<?xml version="1.0"?><nzb><head><meta type="password">p</meta></head><file subject="&quot;a.rar&quot; (1/1)"><groups><group>a.b</group></groups><segments><segment bytes="1" number="1">a@b</segment></segments></file></nzb>"#;
        crate::mangle::mangle(sample, |x| {
            let _ = parse(x);
        });
    }
}
