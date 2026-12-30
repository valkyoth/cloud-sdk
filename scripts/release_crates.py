#!/usr/bin/env python3
"""Publish cloud-sdk workspace crates in crates.io dependency order."""

from __future__ import annotations

import argparse
import hashlib
import json
import subprocess
import sys
import tempfile
from pathlib import Path

sys.dont_write_bytecode = True

import crates_io_transport as transport
from release_state import verify_release_state, worktree_status
from release_versions import CHANGE_KINDS, is_initial, validate_plan_entry
from release_train import (
    parse_version,
    publication_allowed,
    validate_cumulative_package_changes,
    validate_facade_previous_version,
    validate_release_context,
    validate_repository_train,
)

try:
    import tomllib
except ModuleNotFoundError:  # pragma: no cover - release host guard.
    print("Python 3.11+ is required because this script uses tomllib.", file=sys.stderr)
    raise


ROOT = Path(__file__).resolve().parents[1]
DEFAULT_PLAN = ROOT / "release-crates.toml"
RETIRED_PACKAGES = frozenset(
    {
        "cloud-sdk-hetzner-reqwest",
        "cloud-sdk-hetzner-sanitization",
        "cloud-sdk-hetzner-testkit",
    }
)

PUBLISH_ORDER = (
    "cloud-sdk-sanitization",
    "cloud-sdk",
    "cloud-sdk-reqwest",
    "cloud-sdk-testkit",
    "cloud-sdk-hetzner",
    "cloud-sdk-cratesio",
    "cloud-sdk-scaleway",
)


def run(command: list[str], *, dry_run: bool) -> None:
    print(f"+ {' '.join(command)}", flush=True)
    if dry_run:
        return
    subprocess.run(command, cwd=ROOT, check=True)


def capture(command: list[str]) -> str:
    return subprocess.check_output(command, cwd=ROOT, text=True).strip()


def try_capture(command: list[str]) -> str | None:
    result = subprocess.run(
        command,
        cwd=ROOT,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        text=True,
    )
    if result.returncode != 0:
        return None
    return result.stdout.strip()


def load_toml(path: Path) -> dict:
    with path.open("rb") as handle:
        return tomllib.load(handle)


def release_version(plan_path: Path = DEFAULT_PLAN) -> str:
    plan = load_toml(plan_path)
    return plan["release"]["version"]


def cargo_metadata() -> dict:
    raw = capture(["cargo", "metadata", "--format-version", "1", "--no-deps"])
    return json.loads(raw)


def workspace_packages(metadata: dict) -> dict[str, dict]:
    workspace_ids = set(metadata["workspace_members"])
    return {
        package["name"]: package
        for package in metadata["packages"]
        if package["id"] in workspace_ids and package.get("publish") != []
    }


def reject_retired_packages(package_names, *, source: str) -> None:
    retired = tuple(sorted(set(package_names) & RETIRED_PACKAGES))
    if retired:
        raise RuntimeError(f"{source} contains retired packages: {retired}")


def reject_nested_cloud_sdk_packages(package_names, *, source: str) -> None:
    prefix = "cloud-sdk-"
    nested = tuple(
        sorted(
            name
            for name in set(package_names)
            if name.startswith(prefix) and "-" in name.removeprefix(prefix)
        )
    )
    if nested:
        raise RuntimeError(
            f"{source} contains nested cloud-sdk packages; use one crate per "
            f"provider and provider-neutral boundaries: {nested}"
        )


def release_plan(plan_path: Path) -> dict:
    plan = load_toml(plan_path)
    release = plan.get("release", {})
    crates = plan.get("crates", {})
    context = validate_release_context(release)
    version = context["version"]
    if release.get("policy") != "independent":
        raise RuntimeError("release-crates.toml must use policy = \"independent\"")
    reject_retired_packages(PUBLISH_ORDER, source="PUBLISH_ORDER")
    reject_retired_packages(crates, source="release-crates.toml")
    reject_nested_cloud_sdk_packages(PUBLISH_ORDER, source="PUBLISH_ORDER")
    reject_nested_cloud_sdk_packages(crates, source="release-crates.toml")
    if set(crates) != set(PUBLISH_ORDER):
        raise RuntimeError(
            "release-crates.toml crates are not in sync with PUBLISH_ORDER: "
            f"expected {tuple(sorted(PUBLISH_ORDER))}, actual {tuple(sorted(crates))}"
        )
    parse_version(version)
    for package_name, entry in crates.items():
        validate_plan_entry(package_name, entry, version, context["stage"])
    context["crates"] = crates
    return context




def require_clean_tree(*, allow_dirty: bool) -> None:
    if allow_dirty:
        return
    status = worktree_status(ROOT)
    if status:
        print("Refusing to publish from a dirty worktree:", file=sys.stderr)
        print(status, file=sys.stderr)
        print("Commit or stash changes before publishing.", file=sys.stderr)
        sys.exit(1)


def verify_publish_order(packages: dict[str, dict], plan: dict) -> None:
    reject_retired_packages(PUBLISH_ORDER, source="PUBLISH_ORDER")
    reject_retired_packages(packages, source="workspace metadata")
    reject_retired_packages(plan["crates"], source="release plan")
    reject_nested_cloud_sdk_packages(PUBLISH_ORDER, source="PUBLISH_ORDER")
    reject_nested_cloud_sdk_packages(packages, source="workspace metadata")
    reject_nested_cloud_sdk_packages(plan["crates"], source="release plan")
    expected_names = tuple(sorted(PUBLISH_ORDER))
    actual_names = tuple(sorted(packages))
    if actual_names != expected_names:
        raise RuntimeError(
            "release_crates.py PUBLISH_ORDER is not in sync with workspace "
            f"packages: expected {expected_names}, actual {actual_names}"
        )

    seen: set[str] = set()
    for package_name in PUBLISH_ORDER:
        package = packages[package_name]
        planned_version = plan["crates"][package_name]["version"]
        if package["version"] != planned_version:
            raise RuntimeError(
                f"{package_name} is version {package['version']}, "
                f"expected {planned_version}"
            )

        for dependency in package["dependencies"]:
            dependency_name = dependency["name"]
            if dependency_name in packages and dependency_name not in seen:
                raise RuntimeError(
                    f"{package_name} depends on {dependency_name}, but "
                    f"{dependency_name} appears later in PUBLISH_ORDER"
                )
        seen.add(package_name)
    validate_cumulative_package_changes(packages, plan)


def check_release_tag(version: str, *, require_tag: bool) -> None:
    tag = f"v{version}"
    head = try_capture(["git", "rev-parse", "HEAD"])
    tagged_commit = try_capture(["git", "rev-list", "-n", "1", tag])
    if head is None or tagged_commit is None:
        message = f"release tag {tag!r} was not found"
        if require_tag:
            print(f"Refusing to publish: {message}.", file=sys.stderr)
            sys.exit(1)
        print(f"Warning: {message}.", file=sys.stderr)
        return

    if head != tagged_commit:
        message = f"HEAD is not tagged as {tag} (HEAD {head}, {tag} {tagged_commit})"
        if require_tag:
            print(f"Refusing to publish: {message}.", file=sys.stderr)
            sys.exit(1)
        print(f"Warning: {message}.", file=sys.stderr)
        return

    tag_type = try_capture(["git", "cat-file", "-t", tag])
    signature = try_capture(["git", "verify-tag", tag])
    if tag_type != "tag" or signature is None:
        message = f"release tag {tag} is not an annotated, verifiable signed tag"
        if require_tag:
            print(f"Refusing to publish: {message}.", file=sys.stderr)
            sys.exit(1)
        print(f"Warning: {message}.", file=sys.stderr)
        return

    print(f"Signed release tag {tag} points at HEAD and verifies.")


def run_preflight(args: argparse.Namespace) -> None:
    run(["cargo", "audit"], dry_run=args.dry_run)
    if not args.rerun_gate:
        print(
            "Release gate not rerun: the signed tag binds the pre-tag gate and "
            "operator-approved commit."
        )
        return

    version = parse_version(args.version)
    gate = ROOT / "scripts" / f"release_{version[0]}_{version[1]}_gate.sh"
    if gate.exists():
        run([str(gate.relative_to(ROOT))], dry_run=args.dry_run)
    else:
        run(["scripts/checks.sh"], dry_run=args.dry_run)


def publish_plan(plan: dict) -> tuple[str, ...]:
    reject_retired_packages(PUBLISH_ORDER, source="PUBLISH_ORDER")
    reject_retired_packages(plan["crates"], source="release plan")
    reject_nested_cloud_sdk_packages(PUBLISH_ORDER, source="PUBLISH_ORDER")
    reject_nested_cloud_sdk_packages(plan["crates"], source="release plan")
    return tuple(
        package for package in PUBLISH_ORDER if plan["crates"][package]["publish"]
    )


def selected_steps(start_at: str, steps: tuple[str, ...]) -> tuple[str, ...]:
    if not steps:
        return ()
    try:
        index = steps.index(start_at)
    except ValueError as exc:
        raise RuntimeError(f"unknown package for --start-at: {start_at}") from exc
    return steps[index:]


def publish_command(package: str) -> list[str]:
    reject_retired_packages((package,), source="publish request")
    reject_nested_cloud_sdk_packages((package,), source="publish request")
    if package not in PUBLISH_ORDER:
        raise RuntimeError(f"publish request is outside the package allowlist: {package}")
    return ["cargo", "publish", "--locked", "--registry", "crates-io", "-p", package]


def package_checksum(package: str, version: str) -> str:
    # This isolated archive is only for hashing. Both publish commands verify.
    with tempfile.TemporaryDirectory(prefix="cloud-sdk-package-") as target:
        run(["cargo", "package", "--locked", "--registry", "crates-io",
             "--target-dir", target, "--no-verify", "-p", package], dry_run=False)
        path = Path(target) / "package" / f"{package}-{version}.crate"
        with path.open("rb") as archive:
            return hashlib.file_digest(archive, "sha256").hexdigest()


def publish_sequence(args, steps, plan, expected_head, *, prior=()) -> None:
    def verify_state():
        verify_release_state(ROOT, args.version, expected_head, dry_run=args.dry_run)

    packages = (*prior, *steps)
    new_names = {name for name in packages if plan["crates"][name].get("previous_version") == "none"}
    pace = transport.PublicationPace() if new_names and not args.dry_run else None
    # Sparse index records have no timestamp. On resume, conservatively count
    # from startup, crediting time spent verifying the already uploaded packages.
    if pace and prior:
        pace.recorded(bool(new_names.intersection(prior)))
    for package in packages:
        initial = package in new_names
        command = publish_command(package)
        version = plan["crates"][package]["version"]
        verify_state()
        if args.dry_run:
            if package not in prior:
                run(command + ["--dry-run"], dry_run=True)
                run(command, dry_run=True)
            print(f"[dry-run] would verify the indexed checksum for {package} {version}")
            continue
        if package not in prior:
            run(command + ["--dry-run"], dry_run=False)
        checksum = package_checksum(package, version)
        if package not in prior:
            if pace:
                pace.wait(initial)
            print(f"+ {' '.join(command)}", flush=True)
            transport.upload(command, ROOT, package, version, checksum,
                             verify_state=verify_state, initial=initial)
            if pace:
                pace.recorded(initial)
        transport.wait_index(package, version, checksum)
        print(f"Verified {package} {version} in the crates.io index.", flush=True)
        if initial:
            verify_state()
            run(["scripts/check_release_governance.py", "--verify-owner", package], dry_run=False)


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Publish cloud-sdk workspace crates in crates.io order."
    )
    parser.add_argument("--version", default=None)
    parser.add_argument("--plan", default=str(DEFAULT_PLAN))
    parser.add_argument("--start-at", default=None, choices=PUBLISH_ORDER)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--yes", action="store_true")
    parser.add_argument(
        "--rerun-gate",
        action="store_true",
        help="Rerun the full version gate after tag verification.",
    )
    args = parser.parse_args()

    raw_plan_path = Path(args.plan)
    plan_path = raw_plan_path if raw_plan_path.is_absolute() else (ROOT / raw_plan_path)
    plan = release_plan(plan_path.resolve())
    if plan_path.resolve() == DEFAULT_PLAN.resolve():
        validate_repository_train(plan)
        validate_facade_previous_version(plan)
    if args.version is None:
        args.version = plan["version"]
    elif args.version != plan["version"]:
        print(
            f"Refusing to publish: --version {args.version} does not match "
            f"{plan_path.name} release {plan['version']}.",
            file=sys.stderr,
        )
        return 1

    packages = workspace_packages(cargo_metadata())
    verify_publish_order(packages, plan)

    if args.check:
        print("release_crates.py publish order is up to date.")
        print(
            f"release_crates.py release plan is {args.version} "
            f"with stage={plan['stage']}."
        )
        return 0

    if not publication_allowed(plan):
        print(
            "Refusing crates.io publication for a non-public milestone.",
            file=sys.stderr,
        )
        return 1

    require_clean_tree(allow_dirty=args.dry_run)
    expected_head = capture(["git", "rev-parse", "HEAD"])
    check_release_tag(args.version, require_tag=not args.dry_run)
    run(
        ["scripts/validate-release-metadata.sh", "--release"],
        dry_run=args.dry_run,
    )

    planned_publish = publish_plan(plan)
    start_at = args.start_at or (planned_publish[0] if planned_publish else "")
    steps = selected_steps(start_at, planned_publish)

    print(f"Workspace root: {ROOT}")
    print(f"Release version: {args.version}")
    print("Publish sequence:")
    for package in steps:
        version = plan["crates"][package]["version"]
        change = plan["crates"][package]["change"]
        print(f"  - {package} {version} ({change})")
    if not steps:
        print("  - no crates selected for publishing")
    print()

    run_preflight(args)

    if not args.yes:
        answer = input("Type the release version to start publishing: ").strip()
        if answer != args.version:
            print("Version confirmation did not match; aborting.", file=sys.stderr)
            return 1

    prior = planned_publish[:len(planned_publish) - len(steps)]
    publish_sequence(args, steps, plan, expected_head, prior=prior)

    print()
    print("Release publish sequence completed.")
    print(f"Recommended follow-up: cargo info cloud-sdk@{args.version}")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (RuntimeError, ValueError, OSError) as error:
        print(f"Release stopped: {error}", file=sys.stderr)
        raise SystemExit(1) from None
    except subprocess.CalledProcessError as error:
        command = " ".join(str(part) for part in error.cmd)
        print(
            f"Release command failed with status {error.returncode}: {command}",
            file=sys.stderr,
        )
        raise SystemExit(error.returncode) from None
