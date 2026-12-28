//! Same size and text framing contract for every Scaleway corpus.
pub const MAX_INPUT: usize = 16_384;

pub fn run(data: &[u8], exercise: fn(&[u8]) -> bool) {
    if data.len() > MAX_INPUT {
        return;
    }
    exercise(data);
    // Seeds are LF-terminated text. Also try opaque inputs with a meaningful LF.
    if let Some(line) = data.strip_suffix(b"\n") {
        exercise(line);
    }
}
