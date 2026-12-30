//! All texts in English and German, and numbers the way each language writes
//! them.

use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        LazyLock,
    },
};

/// Key, English, German; one per line, separated by tabs.
static TABLE: LazyLock<HashMap<&str, [String; 2]>> = LazyLock::new(|| {
    let line = |l: &'static str| {
        let mut f = l.split('\t');
        let key = f.next()?;
        Some((key, [f.next()?.replace("\\n", "\n"), f.next()?.replace("\\n", "\n")]))
    };
    include_str!("../assets/texts.tsv").lines().filter_map(line).collect()
});
static GERMAN: AtomicBool = AtomicBool::new(false);

pub fn set_language(code: &str) {
    GERMAN.store(code == "de", Relaxed);
}

pub fn t(key: &str) -> &'static str {
    match LazyLock::force(&TABLE).get(key) {
        Some(both) => &both[usize::from(GERMAN.load(Relaxed))],
        None => {
            debug_assert!(false, "missing text: {key}");
            "?"
        }
    }
}

pub fn has(key: &str) -> bool {
    TABLE.contains_key(key)
}

/// Fills `{0}`, `{1}` and so on.
pub fn tf(key: &str, values: &[&str]) -> String {
    let mut out = t(key).to_owned();
    for (i, v) in values.iter().enumerate() {
        out = out.replace(&format!("{{{i}}}"), v);
    }
    out
}

/// What went wrong, in the language of the user. Services explain themselves
/// best, so their words are shown as they are.
pub fn failure(code: &str, message: &str) -> String {
    let key = format!("e_{code}");
    match code {
        "provider" if !message.is_empty() => message.into(),
        // These say exactly what the problem is, but only in English.
        "invalid" if !message.is_empty() && !GERMAN.load(Relaxed) => capital(message),
        "invalid" if !message.is_empty() => format!("{} ({message})", t(&key)),
        _ if has(&key) => t(&key).into(),
        _ => message.into(),
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str() + ".")
}

fn number(value: f64, digits: usize) -> String {
    let s = format!("{value:.digits$}");
    if GERMAN.load(Relaxed) {
        s.replace('.', ",")
    } else {
        s
    }
}

pub fn decimal(value: f64) -> String {
    number(value, 2)
}

pub fn parts(bytes: u64) -> (String, &'static str) {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let (mut n, mut unit) = (bytes as f64, 0);
    while n >= 1000.0 && unit < UNITS.len() - 1 {
        n /= 1024.0;
        unit += 1;
    }
    let digits = if unit == 0 || n >= 100.0 {
        0
    } else if n >= 10.0 {
        1
    } else {
        2
    };
    (number(n, digits), UNITS[unit])
}

pub fn size(bytes: u64) -> String {
    let (n, unit) = parts(bytes);
    format!("{n}\u{a0}{unit}")
}

pub fn rate(bytes: u64) -> String {
    format!("{}/s", size(bytes))
}

pub fn percent(share: f64, digits: usize) -> String {
    format!("{} %", number((share * 100.0).clamp(0.0, 100.0), digits))
}

pub fn duration(seconds: f64) -> String {
    let s = seconds.max(1.0).round() as u64;
    let day = if GERMAN.load(Relaxed) { "T" } else { "d" };
    match s {
        0..60 => format!("{s} s"),
        // Seconds are noise as soon as it takes a few minutes.
        60..180 => format!("{} min {} s", s / 60, s % 60),
        180..3600 => format!("{} min", (s + 30) / 60),
        3600..86_400 => format!("{} h {} min", s / 3600, s % 3600 / 60),
        _ => format!("{} {day} {} h", s / 86_400, s % 86_400 / 3600),
    }
}

pub fn date(ms: i64) -> String {
    let format = if GERMAN.load(Relaxed) { "%d.%m.%Y, %H:%M" } else { "%b %-d, %Y, %-I:%M %p" };
    chrono::DateTime::from_timestamp_millis(ms)
        .map_or(String::new(), |d| d.with_timezone(&chrono::Local).format(format).to_string())
}

/// Last part of a path or address.
pub fn last(path: &str) -> &str {
    path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_that_is_used_exists() {
        let mut missing = Vec::new();
        for f in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap().flatten() {
            let code = std::fs::read_to_string(f.path()).unwrap();
            for start in ["t(\"", "tf(\"", "text(\"", "nav(\""] {
                for (at, _) in code.match_indices(start) {
                    // The end of another word, like in `insert("`.
                    if code[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    let key = code[at + start.len()..].split('"').next().unwrap();
                    if !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !has(key) {
                        missing.push(format!("{key} in {:?}", f.file_name()));
                    }
                }
            }
        }
        missing.retain(|m| !m.contains("text.rs"));
        assert!(missing.is_empty(), "{missing:#?}");
    }

    #[test]
    fn both_languages_fill_the_same_gaps() {
        for (key, [en, de]) in TABLE.iter() {
            assert!(!en.is_empty() && !de.is_empty(), "{key}");
            for gap in ["{0}", "{1}", "{2}", "{query}"] {
                assert_eq!(en.contains(gap), de.contains(gap), "{key} {gap}");
            }
        }
    }

    #[test]
    fn problems_name_their_reason() {
        // However playful, the message has to say what is wrong.
        for (code, word) in [
            ("network", "server"),
            ("diskFull", "disk"),
            ("checksum", "checksum"),
            ("auth", "password"),
            ("expired", "link"),
            ("threat", "threat"),
            ("threatDeleted", "deleted"),
            ("threatLeft", "could not be deleted"),
            ("threatRemoved", "removed"),
            ("threatUnpacked", "archive is still there"),
            ("threatUnpackedLeft", "could not be deleted"),
            ("unprotected", "connection"),
        ] {
            assert!(failure(code, "").contains(word), "{code}");
        }
        assert_eq!(failure("provider", "Plan does not include this"), "Plan does not include this");
    }

    #[test]
    fn writes_numbers() {
        assert_eq!([size(999), size(1_500_000), size(20 << 30)], ["999\u{a0}B", "1.43\u{a0}MB", "20.0\u{a0}GB"]);
        assert_eq!(
            [duration(0.2), duration(100.0), duration(600.0), duration(90_000.0)],
            ["1 s", "1 min 40 s", "10 min", "1 d 1 h"]
        );
    }
}
