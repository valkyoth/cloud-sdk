"""Cargo library selection regressions for prepared-operation coverage."""

from pathlib import Path

from check_prepared_operation_coverage import cargo_library_source
from prepared_coverage_test_support import MANIFEST, run


def assert_library_targets_rejected(directory: Path) -> None:
    """Reject redirected, disabled, missing or ambiguous library targets."""
    redirected_library = run(
        directory,
        manifest=MANIFEST + '\n[lib]\npath = "src/decoy.rs"\n',
        extra_source_files={"decoy.rs": "pub const DECOY: () = ();\n"},
    )
    assert redirected_library.returncode == 1, redirected_library
    assert "does not use canonical src/lib.rs" in redirected_library.stderr
    disabled_automatic_library = run(
        directory,
        manifest=MANIFEST + "autolib = false\n",
    )
    assert disabled_automatic_library.returncode == 1, disabled_automatic_library
    assert "Cargo metadata failed" in disabled_automatic_library.stderr
    missing_library = run(
        directory,
        manifest=(
            MANIFEST
            + 'autolib = false\n\n[[bin]]\nname = "fixture"\n'
            + 'path = "src/main.rs"\n'
        ),
        extra_source_files={"main.rs": "fn main() {}\n"},
    )
    assert missing_library.returncode == 1, missing_library
    assert "library target is missing or ambiguous" in missing_library.stderr
    assert_ambiguous_metadata_rejected(directory)


def assert_ambiguous_metadata_rejected(directory: Path) -> None:
    """Require fail-closed parsing for missing or ambiguous Cargo evidence."""
    manifest_path = (directory / "Cargo.toml").resolve(strict=True)
    source_path = (directory / "src" / "lib.rs").resolve(strict=True)
    package = {
        "manifest_path": str(manifest_path),
        "targets": [{"kind": ["lib"], "src_path": str(source_path)}],
    }
    for packages in ([], [package, package]):
        try:
            cargo_library_source({"packages": packages}, manifest_path)
        except ValueError as error:
            assert "package is missing or ambiguous" in str(error), error
        else:
            raise AssertionError("ambiguous package metadata was accepted")
    ambiguous_targets = dict(package)
    ambiguous_targets["targets"] = package["targets"] * 2
    try:
        cargo_library_source({"packages": [ambiguous_targets]}, manifest_path)
    except ValueError as error:
        assert "library target is missing or ambiguous" in str(error), error
    else:
        raise AssertionError("ambiguous library metadata was accepted")
