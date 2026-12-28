//! Compile reviewed schema constraints once. No regex code ships in provider packages.

use regex_automata::dfa::{Automaton, StartKind, dense};
use regex_automata::nfa::thompson;
use regex_automata::{Anchored, Input};
use std::collections::{BTreeMap, VecDeque};
use std::io::{self, Read, Write};

const MAX_SOURCE: usize = 64 * 1024;
const MAX_OUTPUT: usize = 8 * 1024 * 1024;
const MAX_PATTERNS: usize = 256;
const MAX_PATTERN: usize = 1024;

#[derive(Debug)]
struct Table {
    classes: Vec<u8>,
    steps: Vec<u16>,
    accept: Vec<u16>,
}

fn compile(pattern: &str) -> Result<Table, &'static str> {
    if pattern.is_empty() || pattern.len() > MAX_PATTERN || pattern.chars().any(char::is_control) {
        return Err("invalid pattern");
    }
    // Scaleway's Go expressions use ASCII Perl character classes. Explicit
    // Unicode general categories such as \pL remain Unicode.
    let pattern = pattern
        .replace(r"\w", "[0-9A-Za-z_]")
        .replace(r"\s", r"\t\n\f\r ");
    let dfa = dense::Builder::new()
        .thompson(thompson::Config::new().nfa_size_limit(Some(512 * 1024)))
        .configure(
            dense::Config::new()
                .start_kind(StartKind::Anchored)
                .dfa_size_limit(Some(4 << 20))
                .determinize_size_limit(Some(8 << 20)),
        )
        .build(&format!(r"\A(?:{pattern})\z"))
        .map_err(|_| "invalid or oversized regex")?;
    let start = dfa
        .start_state_forward(&Input::new(b"").anchored(Anchored::Yes))
        .map_err(|_| "no start")?;
    let mut classes = Vec::new();
    let mut representatives = Vec::new();
    for byte in 0..=u8::MAX {
        let class = dfa.byte_classes().get(byte);
        if usize::from(class) == representatives.len() {
            representatives.push(byte);
        }
        classes.push(class);
    }
    let mut queue = VecDeque::from([start]);
    let mut ids = BTreeMap::from([(start, 0_u16)]);
    let mut steps = Vec::new();
    let mut accept = Vec::new();
    // Renumber reachable states in byte order, independently of native DFA layout.
    while let Some(state) = queue.pop_front() {
        if dfa.is_match_state(dfa.next_eoi_state(state)) {
            accept.push(ids[&state]);
        }
        for &byte in &representatives {
            let next = dfa.next_state(state, byte);
            let fresh = u16::try_from(ids.len()).map_err(|_| "too many states")?;
            steps.push(*ids.entry(next).or_insert_with(|| {
                queue.push_back(next);
                fresh
            }));
        }
        if steps.len() > 512 * 1024 {
            return Err("transition limit");
        }
    }
    if accept.is_empty() {
        return Err("unsatisfiable expression");
    }
    Ok(Table {
        classes,
        steps,
        accept,
    })
}

fn generate(input: &str) -> Result<Vec<u8>, &'static str> {
    if input.is_empty() || input.len() > MAX_SOURCE || input.lines().count() > MAX_PATTERNS {
        return Err("invalid input size");
    }
    let mut data = Vec::new();
    for pattern in input.lines() {
        let Table {
            classes,
            steps,
            accept,
        } = compile(pattern)?;
        writeln!(&mut data, "[{classes:?},{steps:?},{accept:?}]")
            .map_err(|_| "failed to encode")?;
        if data.len() > MAX_OUTPUT {
            return Err("output limit");
        }
    }
    Ok(data)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut input = String::new();
    io::stdin()
        .take((MAX_SOURCE + 1) as u64)
        .read_to_string(&mut input)?;
    let data = generate(&input)?;
    io::stdout().write_all(&data)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(table: &Table, text: &str) -> bool {
        let width = usize::from(table.classes[255]) + 1;
        let mut state = 0;
        for byte in text.bytes() {
            state =
                table.steps[usize::from(state) * width + usize::from(table.classes[byte as usize])];
        }
        table.accept.contains(&state)
    }

    #[test]
    fn exact_ascii_and_unicode_categories() -> Result<(), &'static str> {
        let table = compile(r"^[\w.-]+$")?;
        assert!(matches(&table, "Z-0.a_"));
        for bad in ["\u{e5}", "\nfoo", "a\n", "/", ""] {
            assert!(!matches(&table, bad));
        }
        let letters = compile(r"^[_\pL][_\pL0-9]*$")?;
        assert!(matches(&letters, "\u{e5}4"));
        assert!(!matches(&letters, "4\u{e5}"));
        let non_space = compile(r"^[^\s]+$")?;
        assert!(!matches(&non_space, "a b"));
        assert!(matches(&non_space, "abc"));
        Ok(())
    }

    #[test]
    fn rejects_invalid_patterns_and_budgets_before_emission() {
        for input in [
            "",
            "a\n\nb",
            "^bad(",
            r"(?=a)",
            "\0",
            "a\n[",
            "a{999999999}",
        ] {
            assert!(generate(input).is_err());
        }
        assert!(generate(&"x".repeat(MAX_PATTERN + 1)).is_err());
        assert!(generate(&"a\n".repeat(MAX_PATTERNS + 1)).is_err());
        assert!(generate(&"b".repeat(MAX_SOURCE + 1)).is_err());
    }

    #[test]
    fn tables_are_repeatable() -> Result<(), &'static str> {
        let first = generate("^(a|b)*$\n^test$")?;
        assert_eq!(first, generate("^(a|b)*$\n^test$")?);
        Ok(())
    }
}
