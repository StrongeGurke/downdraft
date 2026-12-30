//! Any site, described by the user with an address and CSS selectors.
//! `a.title@href` takes an attribute instead of the text.

use super::{feed, size, Clients, Release};
use crate::{
    model::{Indexer, WebRules},
    Error, Result,
};
use scraper::{ElementRef, Html, Selector};
use url::Url;

fn selector(text: &str) -> Result<(Option<Selector>, Option<String>)> {
    // An `@` inside of brackets belongs to the selector.
    let (css, attribute) = match text.rsplit_once('@') {
        Some((c, a)) if !a.contains([']', '"', '\'']) => (c.trim(), Some(a.trim().to_ascii_lowercase())),
        _ => (text.trim(), None),
    };
    if css.is_empty() {
        return Ok((None, attribute));
    }
    let parsed = Selector::parse(css).map_err(|_| Error::Invalid("a selector is not valid CSS"))?;
    Ok((Some(parsed), attribute))
}

/// Checks the description before it is stored.
pub fn check(url: &str, r: &WebRules) -> Result<()> {
    if !url.contains("{query}") {
        return Err(Error::Invalid("the address needs {query} where the search term goes"));
    }
    if r.rows.trim().is_empty() {
        // Without rows the answer has to be a feed.
        return Ok(());
    }
    if r.title.trim().is_empty() || r.link.trim().is_empty() {
        return Err(Error::Invalid("a title and a link are needed"));
    }
    [&r.rows, &r.title, &r.link, &r.size, &r.seeders, &r.leechers, &r.date].into_iter().try_for_each(|s| selector(s).map(drop))
}

pub async fn search(clients: &Clients, i: &Indexer, query: &str) -> Result<Vec<Release>> {
    check(&i.url, &i.web)?;
    let word = percent_encoding::utf8_percent_encode(query, percent_encoding::NON_ALPHANUMERIC).to_string();
    let url = crate::http::parse_url(&i.url.replace("{query}", &word))?;
    let bytes = clients.text(&url, None).await?;
    if i.web.rows.trim().is_empty() {
        return feed::parse(&bytes, i.web.usenet);
    }
    let (rules, usenet) = (i.web.clone(), i.web.usenet);
    // Parsing a large page takes a moment.
    tokio::task::spawn_blocking(move || rows(&String::from_utf8_lossy(&bytes), &url, &rules, usenet))
        .await
        .map_err(std::io::Error::other)?
}

pub fn rows(html: &str, base: &Url, r: &WebRules, usenet: bool) -> Result<Vec<Release>> {
    let page = Html::parse_document(html);
    let (Some(rows), _) = selector(&r.rows)? else { return Ok(Vec::new()) };
    let fields = [&r.title, &r.link, &r.size, &r.seeders, &r.leechers, &r.date].map(|s| {
        if s.trim().is_empty() {
            Ok(None)
        } else {
            selector(s).map(Some)
        }
    });
    let [title, link, bytes, seeders, leechers, date] = fields;
    let (title, link, bytes, seeders, leechers, date) = (title?, link?, bytes?, seeders?, leechers?, date?);
    let read = |row: ElementRef, f: &Option<(Option<Selector>, Option<String>)>| -> String {
        let Some((css, attribute)) = f else { return String::new() };
        let Some(e) = css.as_ref().map_or(Some(row), |c| row.select(c).next()) else { return String::new() };
        match attribute {
            Some(a) => e.value().attr(a).unwrap_or("").trim().to_owned(),
            None => e.text().collect::<String>().trim().to_owned(),
        }
    };
    let number = |s: String| s.replace(['.', ',', ' '], "").parse::<u32>().ok();
    Ok(page
        .select(&rows)
        .take(super::MAX_RESULTS)
        .map(|row| {
            let to = read(row, &link);
            Release {
                title: read(row, &title),
                size: size(&read(row, &bytes)),
                seeders: number(read(row, &seeders)),
                leechers: number(read(row, &leechers)),
                published: read(row, &date),
                usenet,
                link: if to.is_empty() { to } else { base.join(&to).map(Into::into).unwrap_or_default() },
                ..Release::default()
            }
        })
        .collect())
}
