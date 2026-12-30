use alloc::{string::String, vec};

/// Test-only, JSON-safe ASCII. Keep the shape predictable even when testing
/// individual missing character classes or exact byte limits.
pub(super) fn sample_password(len: usize) -> String {
    let mut bytes = vec![0; len];
    getrandom::fill(&mut bytes).unwrap_or_else(|_| unreachable!("test entropy unavailable"));
    for (index, byte) in bytes.iter_mut().enumerate() {
        let symbols: &[u8] = match index {
            0 => b"ABCDEFGHIJKLMNOP",
            1 => b"abcdefghijklmnop",
            2 => b"23456789",
            3 => b".!-_",
            _ => b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_",
        };
        assert!(symbols.len().is_power_of_two());
        let slot = usize::from(*byte) & symbols.len().saturating_sub(1);
        *byte = *symbols
            .get(slot)
            .unwrap_or_else(|| unreachable!("nonempty alphabet"));
    }
    String::from_utf8(bytes).unwrap_or_else(|_| unreachable!("ASCII test input"))
}

#[test]
fn generated_inputs_preserve_exact_lengths_and_required_classes() {
    for size in [0, 3, 4, 8, 12, 16, 128, 129] {
        let value = sample_password(size);
        assert_eq!(value.len(), size);
        assert!(
            value
                .bytes()
                .all(|b| b.is_ascii_graphic() && !matches!(b, b'"' | b'\\'))
        );
        if size >= 4 {
            assert!(value.chars().any(|c| c.is_ascii_lowercase()));
            assert!(value.chars().any(|c| c.is_ascii_uppercase()));
            assert!(value.chars().any(|c| c.is_ascii_digit()));
            assert!(value.chars().any(|c| c.is_ascii_punctuation()));
        }
    }
}
