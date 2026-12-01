#!/usr/bin/env python3
"""Regression tests for provider capability documentation."""

from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parent.parent
CHECKER = ROOT / "scripts" / "check-provider-capabilities.py"


def run(path: Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [str(CHECKER), str(path)],
        cwd=ROOT,
        check=False,
        capture_output=True,
        text=True,
    )


def main() -> None:
    repository = run(ROOT / "crates" / "cloud-sdk-hetzner" / "README.md")
    assert repository.returncode == 0, repository

    source = (ROOT / "crates" / "cloud-sdk-hetzner" / "README.md").read_text(
        encoding="utf-8"
    )
    with tempfile.TemporaryDirectory() as temporary:
        path = Path(temporary) / "README.md"
        stale_source = source.replace("| 1.1.3 |", "| 1.1.1 |")
        assert stale_source != source
        path.write_text(stale_source, encoding="utf-8")
        stale = run(path)
        assert stale.returncode == 1, stale
        current_client = (
            "End-to-end client | Complete named workflows for all 219 active "
            "Cloud, DNS, Security, Console Storage Box, and Console Inference operations; "
            "custom-endpoint execution remains unavailable"
        )
        path.write_text(
            source.replace(current_client, "End-to-end client | Complete"),
            encoding="utf-8",
        )
        overstated = run(path)
        assert overstated.returncode == 1, overstated

        robot_client = (
            "Robot client | Complete typed contracts for all 89 supported Robot "
            "operations; 45 read-only routes execute directly and every state "
            "change remains permit-gated"
        )
        path.write_text(
            source.replace(robot_client, "Robot client | Complete"),
            encoding="utf-8",
        )
        incomplete_robot = run(path)
        assert incomplete_robot.returncode == 1, incomplete_robot

        metadata = (
            "Server Metadata | Complete strict contracts for all seven canonical "
            "credential-free link-local reads | 1.1.3"
        )
        path.write_text(
            source.replace(metadata, "Server Metadata | Planned | v0.98"),
            encoding="utf-8",
        )
        overstated_metadata = run(path)
        assert overstated_metadata.returncode == 1, overstated_metadata

        path.write_text(source.replace("| Capability | Current coverage | Release status |", "| Hetzner API area | Supported |"), encoding="utf-8")
        ambiguous = run(path)
        assert ambiguous.returncode == 1, ambiguous

    print("6 provider capability documentation tests passed.")


if __name__ == "__main__":
    main()
