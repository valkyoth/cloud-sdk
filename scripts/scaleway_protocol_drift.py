"""Observe changes outside the central Scaleway catalog; never install observations."""

from __future__ import annotations

import hashlib
import re
import sys

from check_scaleway_inventory import DIRECTORY, LOCK, Sources
from check_scaleway_protocols import PROTOCOLS, projection, verify
from provider_drift_model import read_bounded_bytes
from scaleway_compatibility import require
from scaleway_inventory import load_json
from scaleway_protocol_sources import DOC_REV, DOCS, PROVIDER, URLS
from scaleway_source_fetch import MAX_SOURCE

REPO = "https://api.github.com/repos/scaleway/docs-content"
REF = REPO + "/git/ref/heads/main"
REVISION = re.compile(r"[a-f0-9]{40}")
PAGES = {f"pages/{path}.mdx" for path in DOCS.values()}


def latest(raw: bytes) -> str:
    branch = load_json(raw)
    require(branch["ref"] == "refs/heads/main" and branch["object"]["type"] == "commit",
            "expected main commit")
    sha = branch["object"]["sha"]
    require(isinstance(sha, str) and REVISION.fullmatch(sha), "invalid docs revision")
    return sha


def pages(get, revision: str) -> dict:
    require(REVISION.fullmatch(revision), "invalid docs revision")
    root = load_json(get(f"{REPO}/git/trees/{revision}?recursive=1"))
    require(root["sha"] == revision and root["truncated"] is False
            and isinstance(root["tree"], list) and 0 < len(root["tree"]) <= 50000, "incomplete docs tree")
    entries = {}
    for item in root["tree"]:
        path = item["path"]
        if not path.startswith("pages/") or not path.endswith(".mdx"):
            continue
        require(item["mode"] == "100644" and item["type"] == "blob" and len(path) <= 1024
                and path not in entries and REVISION.fullmatch(item["sha"]), "unexpected docs entry")
        entries[path] = item["sha"]
    require(entries, "documentation tree has no pages")
    return entries


def page_changes(before: dict, after: dict) -> list[str]:
    require(PAGES <= before.keys(), "pinned documentation is missing a source")
    changes = []
    for path in sorted(before.keys() | after.keys()):
        if path not in before:
            action = "new document"
        elif path not in after:
            action = "removed document"
        elif before[path] != after[path] and (path in PAGES or
                any(term in path for term in ("/api-", "compatib", "support", "endpoint", "changelog"))):
            action = "changed protocol candidate"
        else:
            continue
        changes.append(f"{action}: {ascii(path)[:280]}")
    return changes


def compare(lock: dict, source: Sources) -> list[str]:
    revision = latest(source.get(REF))
    pinned = pages(source.get, DOC_REV)
    current = pinned if revision == DOC_REV else pages(source.get, revision)
    changes = page_changes(pinned, current)
    archive = Sources(PROTOCOLS)
    documents = {}
    for (name, url), record in zip(URLS.items(), lock["sources"], strict=True):
        if name in PROVIDER:
            url = url.replace(DOC_REV, revision, 1)
        raw = source.get(url)
        documents[name] = raw
        if hashlib.sha256(raw).hexdigest() != record["sha256"]:
            old = archive.get(record["url"], record)
            kind = "whitespace" if old.split() == raw.split() else "source or policy"
            changes.append(f"{name}: {kind} changed at {revision if name in PROVIDER else url}")
    projected = projection(documents, load_json(read_bounded_bytes(LOCK, "Scaleway catalog", MAX_SOURCE)))
    for name in projected:
        if projected[name] != lock["products"][name]:
            changes.append(f"{name}: compatibility or permission projection changed")
    print(f"Scaleway protocols: docs {DOC_REV} -> {revision}; {len(documents)} documents compared")
    return changes


def check() -> int:
    try:
        changes = compare(verify(), Sources(DIRECTORY, live=True))
        for line in changes[:80]:
            print(line)
        if len(changes) > 80:
            print(f"{len(changes) - 80} additional changes require review")
        return int(bool(changes))
    except (OSError, ValueError, TypeError, KeyError, AttributeError, IndexError, RecursionError) as error:
        print(f"Scaleway protocols: incomplete observation: {ascii(str(error))[:300]}", file=sys.stderr)
        return 2
