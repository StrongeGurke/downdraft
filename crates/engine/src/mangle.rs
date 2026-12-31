//! Damaged and hostile variations of a valid input, for the parsers of what
//! comes from others. The same ones in every run, so a failure can be repeated.

/// Hands `parse` the sample cut short, with bytes changed, pieces repeated and
/// pieces removed. It only has to return.
pub fn mangle(sample: &[u8], mut parse: impl FnMut(&[u8])) {
    // xorshift64
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = move |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below.max(1) as u64) as usize
    };
    parse(sample);
    (0..sample.len()).for_each(|n| parse(&sample[..n]));
    for _ in 0..3000 {
        let mut input = sample.to_vec();
        for _ in 0..1 + next(8) {
            let at = next(input.len());
            let end = (at + 1 + next(16)).min(input.len());
            match next(4) {
                0 if at < input.len() => input[at] = next(256) as u8,
                1 => drop(input.drain(at..end)),
                2 => {
                    let piece = input[at..end].to_vec();
                    input.splice(at..at, piece);
                }
                _ => {
                    // What parsers tend to trip over.
                    const ODD: [&[u8]; 8] = [b"\0", b"-1", b"99999999999999999999", b"<", b"\"", b":", b"\r\n", b"\xff\xfe"];
                    let odd = ODD[next(ODD.len())];
                    input.splice(at..at, odd.iter().copied());
                }
            }
        }
        parse(&input);
    }
}
