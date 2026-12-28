//! Text fixtures can spell arbitrary bytes. Non-prefixed inputs stay raw.
use std::borrow::Cow;

pub fn bytes(input: &[u8]) -> Option<Cow<'_, [u8]>> {
    let Some(hex) = input.strip_prefix(b"hex:") else {
        return Some(Cow::Borrowed(input));
    };
    let (pairs, remainder) = hex.as_chunks::<2>();
    if !remainder.is_empty() {
        return None;
    }
    pairs
        .iter()
        .map(|pair| {
            if !pair.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            u8::from_str_radix(core::str::from_utf8(pair).ok()?, 16).ok()
        })
        .collect::<Option<Vec<_>>>()
        .map(Cow::Owned)
}
