use simd_yenc::{crc32, decode, DecoderState};

#[derive(Debug, PartialEq)]
pub struct Part {
    pub name: String,
    /// Size of the whole file.
    pub size: u64,
    /// Position of this part.
    pub offset: u64,
    pub data: Vec<u8>,
}

/// Decodes one article. `None` means it is damaged.
pub fn parse(body: &[u8]) -> Option<Part> {
    let start = find(body, b"=ybegin ")?;
    let (head, mut rest) = line(&body[start..]);
    let head = String::from_utf8_lossy(head).into_owned();
    // The name comes last and may contain spaces.
    let (fields, name) = head.split_once(" name=")?;
    let size = field(fields, "size")?;
    let mut offset = 0;
    let mut expected = size;
    if rest.starts_with(b"=ypart ") {
        let (part, tail) = line(rest);
        let part = String::from_utf8_lossy(part);
        let (begin, end) = (field(&part, "begin")?, field(&part, "end")?);
        offset = begin.checked_sub(1)?;
        expected = end.checked_sub(offset)?;
        rest = tail;
    }
    let end = rfind(rest, b"\r\n=yend ")?;
    let tail = String::from_utf8_lossy(line(&rest[end + 2..]).0).into_owned();
    let coded = &rest[..end];
    let mut data = vec![0; coded.len()];
    let n = decode(true, coded, &mut data, &mut DecoderState::default());
    data.truncate(n);
    let sum = text(&tail, "pcrc32").or_else(|| text(&tail, "crc32").filter(|_| offset == 0 && expected == size));
    let intact = sum.and_then(|s| u32::from_str_radix(s, 16).ok()).is_none_or(|s| s == crc32(0, &data));
    (data.len() as u64 == expected && offset.checked_add(expected)? <= size && intact).then(|| Part {
        name: crate::file::sanitize(name.trim().trim_matches('"')),
        size,
        offset,
        data,
    })
}

fn line(s: &[u8]) -> (&[u8], &[u8]) {
    match s.iter().position(|&b| b == b'\n') {
        Some(i) => (s[..i].strip_suffix(b"\r").unwrap_or(&s[..i]), &s[i + 1..]),
        None => (s, &[]),
    }
}

fn text<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split_whitespace().find_map(|w| w.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v))
}

fn field(line: &str, key: &str) -> Option<u64> {
    text(line, key)?.parse().ok()
}

fn find(s: &[u8], what: &[u8]) -> Option<usize> {
    s.windows(what.len()).position(|w| w == what)
}

fn rfind(s: &[u8], what: &[u8]) -> Option<usize> {
    s.windows(what.len()).rposition(|w| w == what)
}

/// Encodes a part the way posting software does.
#[cfg(test)]
pub fn build(name: &str, all: &[u8], offset: usize, len: usize) -> Vec<u8> {
    let data = &all[offset..offset + len];
    let mut out = format!("=ybegin part=1 line=128 size={} name={name}\r\n", all.len()).into_bytes();
    out.extend(format!("=ypart begin={} end={}\r\n", offset + 1, offset + len).bytes());
    let coded = simd_yenc::encode(data, 128);
    for l in coded.split(|&b| b == b'\n') {
        if l.starts_with(b".") {
            out.push(b'.');
        }
        out.extend_from_slice(l);
        out.push(b'\n');
    }
    out.pop();
    out.extend(format!("\r\n=yend size={len} part=1 pcrc32={:08x}\r\n.\r\n", crc32(0, data)).bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_damage() {
        let all: Vec<u8> = (0..5000u32).map(|i| (i * 7 % 256) as u8).collect();
        let body = build("my file.bin", &all, 1000, 3000);
        let p = parse(&body).unwrap();
        assert_eq!((p.name.as_str(), p.size, p.offset, p.data.as_slice()), ("my file.bin", 5000, 1000, &all[1000..4000]));
        let mut broken = body.clone();
        broken[200] = broken[200].wrapping_add(1).max(b'0');
        assert!(parse(&broken).is_none());
        for n in (0..body.len()).step_by(97) {
            // Without the checksum at the very end the size still has to match.
            assert!(parse(&body[..n]).is_none_or(|p| p.data == all[1000..4000]));
        }
        assert!(parse(b"=ybegin line=1 size=1 name=x\r\n=ypart begin=0 end=9\r\na\r\n=yend size=1\r\n.\r\n").is_none());
    }
}

#[cfg(test)]
mod hostile {
    use super::*;

    #[test]
    fn damaged_input_never_panics() {
        let sample = b"=ybegin part=1 total=2 line=128 size=10 name=a.bin\r\n=ypart begin=1 end=5\r\nabcde\r\n=yend size=5 part=1 pcrc32=00000000\r\n";
        crate::mangle::mangle(sample, |x| {
            let _ = parse(x);
        });
    }
}
