/// Upper bound for a single batch, protects against typos such as `[1-99999999]`.
const MAX_BATCH: usize = 5000;

/// Expands `[01-20]` and `[a-f]` ranges. Numbers keep their zero padding and
/// several ranges in one address are combined.
pub fn expand(pattern: &str) -> Vec<String> {
    let mut out = Vec::new();
    expand_into(pattern, "", &mut out);
    out
}

fn expand_into(rest: &str, prefix: &str, out: &mut Vec<String>) {
    let mut from = 0;
    while let Some(open) = rest[from..].find('[').map(|i| i + from) {
        let Some(close) = rest[open..].find(']').map(|i| i + open) else { break };
        if let Some(values) = parse_range(&rest[open + 1..close]) {
            for v in values {
                if out.len() >= MAX_BATCH {
                    return;
                }
                expand_into(&rest[close + 1..], &format!("{prefix}{}{v}", &rest[..open]), out);
            }
            return;
        }
        from = open + 1;
    }
    out.push(format!("{prefix}{rest}"));
}

fn parse_range(s: &str) -> Option<Vec<String>> {
    let (a, b) = s.split_once('-')?;
    if let (&[x], &[y]) = (a.as_bytes(), b.as_bytes()) {
        if x.is_ascii_alphabetic() && y.is_ascii_alphabetic() && x <= y {
            return Some((x..=y).map(|c| (c as char).to_string()).collect());
        }
    }
    if a.is_empty() || !a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (from, to): (u64, u64) = (a.parse().ok()?, b.parse().ok()?);
    let width = if a.starts_with('0') { a.len() } else { 0 };
    (from <= to).then(|| (from..=to).take(MAX_BATCH).map(|n| format!("{n:0width$}")).collect())
}

/// Finds all http(s) addresses and magnet links in arbitrary text, in order and without duplicates.
pub fn extract_urls(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for token in text.split(|c: char| c.is_whitespace() || matches!(c, '"' | '<' | '>' | '\'')) {
        // Magnet links contain the addresses of trackers, so they come first.
        let Some(at) = ["magnet:?", "http://", "https://"].iter().find_map(|p| token.find(p)) else { continue };
        let candidate = token[at..].trim_end_matches([',', ';']);
        let valid = url::Url::parse(candidate).is_ok_and(|u| u.has_host() || u.scheme() == "magnet");
        if valid && !out.iter().any(|u| u == candidate) {
            out.push(candidate.to_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_padded_numbers_and_letters() {
        assert_eq!(expand("http://x/f[08-10].zip"), ["http://x/f08.zip", "http://x/f09.zip", "http://x/f10.zip"]);
        assert_eq!(expand("http://x/[a-b][1-2]"), ["http://x/a1", "http://x/a2", "http://x/b1", "http://x/b2"]);
    }

    #[test]
    fn leaves_other_brackets_alone() {
        assert_eq!(expand("http://[::1]/a"), ["http://[::1]/a"]);
        assert_eq!(expand("http://x/[draft]/[1-2]"), ["http://x/[draft]/1", "http://x/[draft]/2"]);
        assert_eq!(expand("http://x/[9-1]"), ["http://x/[9-1]"]);
    }

    #[test]
    fn caps_size() {
        assert_eq!(expand("http://x/[1-99999999]").len(), MAX_BATCH);
        assert_eq!(expand("http://x/[1-9999]/[1-9999]").len(), MAX_BATCH);
    }

    #[test]
    fn finds_urls_in_text() {
        let text = "see https://a.example/x.zip, and <a href=\"http://b.example/y\">\nhttps://a.example/x.zip ftp://no";
        assert_eq!(extract_urls(text), ["https://a.example/x.zip", "http://b.example/y"]);
    }
}
