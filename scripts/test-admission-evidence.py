#!/usr/bin/env python3
"""Negative tests for manifest/lock/document admission binding."""
from pathlib import Path
import tempfile
import check_admission_evidence as checker

FILES = (
    "Cargo.toml", "Cargo.lock", "tools/prepared-coverage-check/Cargo.toml",
    "tools/prepared-coverage-check/Cargo.lock", "docs/dependency-admission-rustix.md",
    "docs/dependency-admission-prepared-coverage.md",
    "docs/dependency-admission-reqwest.md", "docs/dependency-admission-serde.md",
    "tests/reqwest-feature-unification/Cargo.toml",
    "tests/reqwest-feature-unification/Cargo.lock", "fuzz/Cargo.lock",
    "docs/dependency-admission-ssh-public-key.md",
    "docs/dependency-admission-pacn.md", "crates/cloud-sdk-scaleway/Cargo.toml",
)


def main():
    checker.validate(checker.ROOT)
    cases = [
        (FILES[12], "| `pacn` | `0.1.0`", "| `pacn` | `0.1.1`"),
        *((FILES[i], "a4ea0816", "00000000") for i in (1, 10, 12)),
        (FILES[0], 'pacn = { version = "=0.1.0"', 'pacn = { version = "0.1.0"'),
        (FILES[13], 'pacn = { workspace = true, optional = true }', 'pacn = { workspace = true }'),
        (FILES[13], 'ingestion = ["alloc", "dep:pacn"', 'ingestion = ["alloc"'),
        (FILES[4], "- Version: `1.1.7`", "- Version: `1.1.4`"),
        (FILES[4], "78fc2861", "00000000"),
        (FILES[5], "| `syn` | `3.0.12`", "| `syn` | `3.0.10`"),
        (FILES[5], "b72eeaa6", "00000000"),
        (FILES[5], "35b405fd", "00000000"),
        (FILES[5], "27fbff2b", "00000000"),
        (FILES[5], "41d60ef0", "00000000"),
        (FILES[2], '"dfa-build", "syntax"', '"dfa-build", "hybrid", "syntax"'),
        (FILES[5], "| `saphyr`", "| `other`"),
        (FILES[0], 'version = "=1.1.7"', 'version = "=1.1.4"'),
        (FILES[2], 'version = "=3.0.12"', 'version = "=3.0.10"'),
        (FILES[2], 'version = "=0.5.0"', 'version = "=0.4.1"'),
        (FILES[2], 'default-features = false', 'default-features = true'),
        (FILES[2], '"parsing", "visit"', '"parsing"'),
        (FILES[3], 'checksum = "b72eeaa6', 'checksum = "00000000'),
        (FILES[6], "| `tokio` | `1.55.1`", "| `tokio` | `1.55.0`"),
        (FILES[0], 'version = "=1.55.1"', 'version = "=1.55.0"'),
        (FILES[8], 'version = "=1.55.1"', 'version = "=1.55.0"'),
        (FILES[8], 'features = ["rt"]', 'features = ["rt", "net"]'),
        (FILES[6], "Tokio registry SHA-256:", "Tokio registry SHA-256: stale\nTokio registry SHA-256:"),
        *((FILES[i], "a24fcb98", "00000000") for i in (1, 6, 9, 10)),
        (FILES[6], "| `url` | `2.5.9`", "| `url` | `2.5.8`"),
        (FILES[6], "| `cloud-sdk-sanitization` | `1.2.0`", "| `cloud-sdk-sanitization` | `1.1.2`"),
        (FILES[7], "| `cloud-sdk-sanitization` | `1.2.0`", "| `cloud-sdk-sanitization` | `1.1.2`"),
        (FILES[7], "| `serde_json`", "| `serde` | `1.0.230` | duplicate | MIT | disabled |\n| `serde_json`"),
        (FILES[7], "| `serde` | `1.0.230` | optional normal dependency | MIT OR Apache-2.0 | disabled |\n", ""),
        (FILES[6], "| Crate | Version | Role | Default features |", "| Crate | Role |"),
        (FILES[11], "| `base64-ng` | `2.1.4`", "| `base64-ng` | `2.0.3`"),
        (FILES[11], "| `sha2`", "| `md-5`"),
        (FILES[1], 'name = "url"\nversion = "2.5.9"', 'name = "url"\nversion = "2.5.10"'),
        (FILES[1], 'name = "url"\nversion = "2.5.9"',
         'name = "url"\nversion = "2.5.8"\n\n[[package]]\nname = "url"\nversion = "2.5.9"'),
    ]
    for filename, before, after in cases:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name in FILES:
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                text = (checker.ROOT / name).read_text()
                if name == filename:
                    assert before in text
                    text = text.replace(before, after, 1)
                path.write_text(text)
            try:
                checker.validate(root)
            except ValueError:
                pass
            else:
                raise AssertionError(f"accepted stale admission: {filename} {before}")
    with tempfile.TemporaryDirectory() as directory:
        try:
            checker.validate(Path(directory))
        except OSError:
            pass
        else:
            raise AssertionError("missing evidence accepted")
    print(f"{len(cases) + 1} admission-evidence rejection cases passed.")


if __name__ == "__main__":
    main()
