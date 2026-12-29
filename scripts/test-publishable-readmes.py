#!/usr/bin/env python3
"""Regression tests for immutable crates.io README wording."""

from __future__ import annotations

from pathlib import Path
import subprocess
import tempfile
import shlex
import tomllib


ROOT = Path(__file__).resolve().parent.parent
CHECKER = ROOT / "scripts" / "check_publishable_readmes.sh"


def run(*paths: Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [str(CHECKER), *(str(path) for path in paths)],
        cwd=ROOT,
        check=False,
        capture_output=True,
        text=True,
    )


def test_repository_readmes() -> None:
    result = run()
    assert result.returncode == 0, result


def test_stable_wording() -> None:
    with tempfile.TemporaryDirectory() as temporary:
        readme = Path(temporary) / "README.md"
        readme.write_text(
            "Published versions are on crates.io. Every candidate needs a pentest.\n",
            encoding="ascii",
        )
        result = run(readme)
        assert result.returncode == 0, result


def test_development_status_is_rejected() -> None:
    phrases = (
        "Status: implementation stop reached",
        "Status: pentest required",
        "The latest published release is v0.19.0",
        "The latest published provider release is 0.17.0",
        "The current main branch is preparing the workspace 0.20.0 release",
        "The planned provider 0.17.1 changes metadata",
    )
    with tempfile.TemporaryDirectory() as temporary:
        directory = Path(temporary)
        for index, phrase in enumerate(phrases):
            readme = directory / f"README-{index}.md"
            readme.write_text(phrase + "\n", encoding="ascii")
            result = run(readme)
            assert result.returncode == 1, (phrase, result)
            assert "development-only release status" in result.stderr


def test_missing_file_is_rejected() -> None:
    with tempfile.TemporaryDirectory() as temporary:
        missing = Path(temporary) / "missing.md"
        result = run(missing)
        assert result.returncode == 2, result
        assert "missing file" in result.stderr


def test_first_party_dependency_versions_are_exact() -> None:
    with tempfile.TemporaryDirectory() as temporary:
        readme = Path(temporary) / "README.md"
        readme.write_text(
            """```toml
[dependencies]
cloud-sdk = "0.99.0"
cloud-sdk-reqwest = { version = "=1.2.0" }
```
""",
            encoding="ascii",
        )
        result = run(readme)
        assert result.returncode == 1, result
        assert "cloud-sdk must use exact version =1.2.0" in result.stderr

        readme.write_text(
            """```toml
[dependencies]
cloud-sdk = "=1.2.0"
cloud-sdk-reqwest = { version = "=1.2.0" }
```
""",
            encoding="ascii",
        )
        result = run(readme)
        assert result.returncode == 0, result


def test_invalid_toml_fence_is_rejected() -> None:
    with tempfile.TemporaryDirectory() as temporary:
        readme = Path(temporary) / "README.md"
        readme.write_text(
            "```toml\n[dependencies\ncloud-sdk = \"1.0.0\"\n```\n",
            encoding="ascii",
        )
        result = run(readme)
        assert result.returncode == 1, result
        assert "TOML example is invalid" in result.stderr


def test_commonmark_toml_fences_are_enforced() -> None:
    fences = (
        ("```TOML", "```"),
        ("~~~toml", "~~~"),
        ('```toml title="Cargo.toml"', "```"),
        ("````toml", "`````"),
        ('```{.toml title="Cargo.toml"}', "```"),
        ('```{#cargo .toml title="Cargo.toml"}', "```"),
    )
    with tempfile.TemporaryDirectory() as temporary:
        readme = Path(temporary) / "README.md"
        for opening, closing in fences:
            readme.write_text(
                f"{opening}\n[dependencies]\ncloud-sdk = \"0.99.0\"\n{closing}\n",
                encoding="ascii",
            )
            result = run(readme)
            assert result.returncode == 1, (opening, result)
            assert "cloud-sdk must use exact version =1.2.0" in result.stderr


def test_dependency_tables_override_missing_or_incorrect_languages() -> None:
    fences = (
        ("```", "```"),
        ("```text", "```"),
        ("~~~{#cargo .example}", "~~~"),
    )
    with tempfile.TemporaryDirectory() as temporary:
        readme = Path(temporary) / "README.md"
        for opening, closing in fences:
            readme.write_text(
                f'{opening}\n[dependencies]\ncloud-sdk = "0.99.0"\n{closing}\n',
                encoding="ascii",
            )
            result = run(readme)
            assert result.returncode == 1, (opening, result)
            assert "cloud-sdk must use exact version =1.2.0" in result.stderr


def test_cargo_dependency_table_variants_are_detected() -> None:
    examples = (
        '[dev-dependencies]\ncloud-sdk = "0.99.0"',
        '[build-dependencies]\ncloud-sdk = "0.99.0"',
        '[target.\'cfg(unix)\'.dependencies]\ncloud-sdk = "0.99.0"',
        '[dependencies.cloud-sdk]\nversion = "0.99.0"',
        '["dependencies"]\ncloud-sdk = "0.99.0"',
        'dependencies.cloud-sdk = "0.99.0"',
        (
            '[target.\'cfg(unix)\'.dependencies.cloud-sdk]\n'
            'version = "0.99.0"'
        ),
    )
    with tempfile.TemporaryDirectory() as temporary:
        readme = Path(temporary) / "README.md"
        for example in examples:
            readme.write_text(
                f"```text\n{example}\n```\n",
                encoding="ascii",
            )
            result = run(readme)
            assert result.returncode == 1, (example, result)
            assert "cloud-sdk must use exact version =1.2.0" in result.stderr


def test_malformed_dotted_dependency_fails_closed() -> None:
    with tempfile.TemporaryDirectory() as temporary:
        readme = Path(temporary) / "README.md"
        readme.write_text(
            """```text
dependencies.cloud-sdk = "0.99.0"
broken = [
```
""",
            encoding="ascii",
        )
        result = run(readme)
        assert result.returncode == 1, result
        assert "TOML example is invalid" in result.stderr


def test_non_toml_blocks_without_dependencies_are_ignored() -> None:
    examples = (
        "```rust\nfn main() {}\n```\n",
        "```text\nnot valid TOML = but valid prose\n```\n",
        "```text\ntitle = \"valid unrelated TOML\"\n```\n",
        "```text\nmy-dependencies = \"cloud-sdk\"\nbroken = [\n```\n",
        "```text\ndependencies = \"not-cloud-sdk\"\nbroken = [\n```\n",
    )
    with tempfile.TemporaryDirectory() as temporary:
        readme = Path(temporary) / "README.md"
        for example in examples:
            readme.write_text(example, encoding="ascii")
            result = run(readme)
            assert result.returncode == 0, (example, result)


def test_unterminated_toml_variants_fail_closed() -> None:
    with tempfile.TemporaryDirectory() as temporary:
        readme = Path(temporary) / "README.md"
        for opening in ("```TOML", "~~~toml", '```toml title="Cargo.toml"'):
            readme.write_text(
                f"{opening}\n[dependencies]\ncloud-sdk = \"0.99.0\"\n",
                encoding="ascii",
            )
            result = run(readme)
            assert result.returncode == 1, (opening, result)
            assert "unterminated TOML fence" in result.stderr

        readme.write_text(
            '```text\n[dependencies]\ncloud-sdk = "=1.2.0"\n',
            encoding="ascii",
        )
        result = run(readme)
        assert result.returncode == 1, result
        assert "unterminated TOML fence" in result.stderr


def test_cargo_add_examples_match_workspace_features() -> None:
    manifests = {
        tomllib.loads(path.read_text())["package"]["name"]: tomllib.loads(path.read_text())
        for path in (ROOT / "crates").glob("*/Cargo.toml")
    }
    paths = [ROOT / "README.md", *(ROOT / "crates").glob("*/README.md")]
    for path in paths:
        text = path.read_text()
        commands = [shlex.split(line) for line in text.splitlines() if line.startswith("cargo add ")]
        assert commands, path
        for command in commands:
            if command[2:3] == ["serde_json"]:
                assert path.parent.name == "cloud-sdk-hetzner"
                assert command[3:] == ["--no-default-features", "--features", "alloc"]
                continue
            crates, features = [], []
            tokens = iter(command[2:])
            for token in tokens:
                if token == "--features":
                    features.extend(next(tokens).split(","))
                elif token == "--path":
                    assert next(tokens).startswith("/path/to/cloud-sdk/crates/")
                elif token in {"--dev", "--no-default-features"}:
                    continue
                else:
                    assert token in manifests, (path, token)
                    crates.append(token)
            assert crates, path
            if features:
                assert len(crates) == 1, command
                assert set(features) <= set(manifests[crates[0]].get("features", {})), command
        assert not any(line.startswith("cloud-sdk") and '"=' in line for line in text.splitlines()), path
    assert (ROOT / "README.md").read_bytes() == (ROOT / "crates/cloud-sdk/README.md").read_bytes()
    table = (ROOT / "README.md").read_text().split("## Provider Roadmap", 1)[-1]
    assert "architecture probe |" not in table
    assert "Hetzner Cloud & Robot" in table


def test_default_dependencies_match_cargo() -> None:
    lines = (ROOT / "README.md").read_text(encoding="utf-8").splitlines()
    [row] = [line for line in lines if line.startswith("| Default runtime dependencies |")]
    packages = subprocess.run(
        ["cargo", "tree", "--locked", "-p", "cloud-sdk", "--target", "all",
         "--edges", "normal", "--prefix", "none"],
        cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True,
    ).stdout.splitlines()
    assert packages and packages[0].startswith("cloud-sdk v"), packages
    expected = {line.split()[0] for line in packages[1:]}
    assert sorted(row.split("`")[1::2]) == sorted(expected), (row, expected)


def test_offline_examples_match_the_checked_commands() -> None:
    commands = [
        line for line in (ROOT / "scripts/checks.sh").read_text().splitlines()
        if line.startswith("cargo run --locked -p ") and " --example " in line
    ]
    assert len(commands) == 3
    root = (ROOT / "README.md").read_text()
    providers = set()
    for command in commands:
        args = shlex.split(command)
        name = args[args.index("-p") + 1]
        providers.add(name)
        provider = ROOT / "crates" / name
        assert command in root.splitlines()
        assert command in (provider / "README.md").read_text().splitlines()
        assert (provider / "examples" / f"{args[-1]}.rs").is_file()
    assert providers == {"cloud-sdk-hetzner", "cloud-sdk-cratesio", "cloud-sdk-scaleway"}


def main() -> None:
    test_repository_readmes()
    test_stable_wording()
    test_development_status_is_rejected()
    test_missing_file_is_rejected()
    test_first_party_dependency_versions_are_exact()
    test_invalid_toml_fence_is_rejected()
    test_commonmark_toml_fences_are_enforced()
    test_dependency_tables_override_missing_or_incorrect_languages()
    test_cargo_dependency_table_variants_are_detected()
    test_malformed_dotted_dependency_fails_closed()
    test_non_toml_blocks_without_dependencies_are_ignored()
    test_unterminated_toml_variants_fail_closed()
    test_cargo_add_examples_match_workspace_features()
    test_default_dependencies_match_cargo()
    test_offline_examples_match_the_checked_commands()
    print("15 publishable README regression groups passed.")


if __name__ == "__main__":
    main()
