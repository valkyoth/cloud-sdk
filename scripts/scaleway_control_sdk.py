"""Observe the official Go SDK and changelog as evidence, never authority."""

from __future__ import annotations

from datetime import datetime, timedelta
import re

from provider_drift_model import canonical_sha256
from scaleway_control_report import Profile
from scaleway_inventory import load_json, sdk_families
from scaleway_source_fetch import InventoryError, SDK_REVISION, SDK_TREE

REPOSITORY = "https://api.github.com/repos/scaleway/scaleway-sdk-go"
SDK_REF = REPOSITORY + "/git/ref/heads/main"
SDK_RELEASES = REPOSITORY + "/releases"
COMMIT = re.compile(r"[a-f0-9]{40}")
TAG = re.compile(r"v[0-9]+\.[0-9]+\.[0-9]+(?:-(?:alpha|beta|rc)\.[0-9]+)?")


def timestamp(value: str) -> datetime:
    if not isinstance(value, str) or not re.fullmatch(
            r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d{1,6})?(?:Z|\+00:00)", value):
        raise InventoryError("invalid UTC observation time")
    stamp = datetime.fromisoformat(value.replace("Z", "+00:00"))
    if stamp.utcoffset() != timedelta(0):
        raise InventoryError("observation time must be UTC")
    return stamp


def tree_profile(index: str, tree: dict, revision: str, entries: list[dict]) -> Profile:
    """Compare every generated blob, including auxiliary files within one version."""
    if not isinstance(tree, dict) or tree.get("sha") != revision or not COMMIT.fullmatch(revision):
        raise InventoryError("SDK tree does not match the observed commit")
    families = sdk_families(tree)
    documented = {(entry["family"], entry["version"]) for entry in entries}
    result = Profile(index)
    result.add("schemas", "sdk/revision", {"commit": revision}, "SDK commit " + revision)
    for family, version in sorted(families):
        result.add("schemas", f"sdk/version/{family}/{version}", {})
        if (family, version) not in documented:
            result.add("schemas", f"sdk/only/{family}/{version}", {}, f"SDK-only {family} {version}")
    changelog = False
    for item in tree["tree"]:
        path = item["path"]
        if path == "CHANGELOG.md":
            changelog = True
        elif not (path.startswith("api/") and path.endswith("_sdk.go")):
            continue
        if (item.get("type") != "blob" or item.get("mode") != "100644"
                or not isinstance(item.get("sha"), str) or not COMMIT.fullmatch(item["sha"])
                or type(item.get("size")) is not int or item["size"] < 1):
            raise InventoryError("incomplete SDK blob evidence")
        result.add("schemas", "sdk/" + path.lower(), {"blob": item["sha"], "bytes": item["size"]})
    if not changelog:
        raise InventoryError("official SDK changelog is missing")
    return result


def releases(profile: Profile, raw: bytes, observed_at: str) -> None:
    """Count new release notes, including prereleases; don't infer removals by age."""
    since = timestamp(observed_at)
    values = load_json(raw)
    if not isinstance(values, list) or not 1 <= len(values) <= 30:
        raise InventoryError("unsupported release changelog window")
    tags, overlap = set(), False
    for value in values:
        if not isinstance(value, dict):
            raise InventoryError("invalid release entry")
        tag, body = value.get("tag_name"), value.get("body")
        if (not isinstance(tag, str) or len(tag) > 64 or not TAG.fullmatch(tag) or tag in tags
                or value.get("draft") is not False or type(value.get("prerelease")) is not bool
                or not isinstance(body, str) or not body.strip()):
            raise InventoryError("duplicate or malformed release evidence")
        tags.add(tag)
        published = timestamp(value.get("published_at"))
        if published <= since:
            overlap = True
            continue
        digest = canonical_sha256(body)
        profile.add("schemas", "sdk/release/" + tag, {
            "published": value["published_at"], "prerelease": value["prerelease"],
            "notes": digest,
        }, f"SDK release {tag} {published.date()} notes-sha256:{digest}")
    if not overlap:
        raise InventoryError("SDK changelog window does not reach the baseline")


def observe_sdk(get, baseline: dict, pinned_tree: dict, entries: list[dict]) -> Profile:
    """Resolve main once. Never follow URLs supplied by a GitHub response."""
    ref = load_json(get(SDK_REF))
    if (not isinstance(ref, dict) or ref.get("ref") != "refs/heads/main"
            or not isinstance(ref.get("object"), dict) or ref["object"].get("type") != "commit"):
        raise InventoryError("unexpected SDK ref")
    revision = ref["object"].get("sha")
    if not isinstance(revision, str) or not COMMIT.fullmatch(revision):
        raise InventoryError("invalid SDK revision")
    if revision == SDK_REVISION:
        tree = pinned_tree
    else:
        tree = load_json(get(SDK_TREE.replace(SDK_REVISION, revision)))
    current = tree_profile(baseline["sources"][0]["sha256"], tree, revision, entries)
    releases(current, get(SDK_RELEASES), baseline["observed_at"])
    return current
