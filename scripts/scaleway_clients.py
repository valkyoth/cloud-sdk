#!/usr/bin/env python3
"""Independent pinned public SDK corroboration. Never import or execute the clients."""
from __future__ import annotations

import argparse
from functools import lru_cache
import gzip
import hashlib
from io import BytesIO
import re
from pathlib import Path
import sys
import tarfile

from provider_drift_model import canonical_bytes, read_bounded_bytes
from scaleway_inventory import ROOT, load_json
from scaleway_path import validate_operation_path
from scaleway_source_fetch import InventoryError, fetch

DIRECTORY = ROOT / "provider-drift/scaleway/clients"
PINS = {
    # Never expand unreviewed archive members, even into an isolated directory.
    "python": ("50a9355af28be8ff96c49e2db36ecbe334da2436",
               "9decf5975a82a47b93b49cbcdcea05a03ea1f2787a4c709954499542c02f01ab"),
    "js": ("bdcf7d6b598465431a728b81a165c58b21ffa861",
           "ee71a5b1d9bf0cdaf19aeb3a841765b44da4a5838697277bb814de506d73cab3"),
}
MAX_FILE = 256 * 1024
MAX_COMPRESSED = 2 * 1024 * 1024
AUDIT_TYPES = "packages_generated/audit_trail/src/v1alpha1/types.gen.ts"
SELECT = {
    "python": re.compile(r"scaleway-async/scaleway_async/(?:[a-z0-9_]+/v[a-z0-9]+|std)"
                         r"/(?:api|types|marshalling)\.py"),
    "js": re.compile(r"packages_generated/[a-z_0-9-]+/src/v[a-z0-9]+/api\.gen\.ts"),
}


def require(condition: object, message: str) -> None:
    if not condition:
        raise InventoryError(message)


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def select(client: str, data: bytes) -> dict[str, bytes]:
    """The SHA-256 pin is checked *before* opening a gzip or a tar reader."""
    rev, sha = PINS[client]
    require(len(data) <= MAX_COMPRESSED and digest(data) == sha, "SDK archive identity changed")
    result = {}
    prefix = f"scaleway-sdk-{client}-{rev}/"
    with tarfile.open(fileobj=BytesIO(data), mode="r|gz") as archive:
        for index, member in enumerate(archive):
            require(index < 12000, "excessive archive members")
            name = member.name.removeprefix(prefix)
            if name != "LICENSE" and not SELECT[client].fullmatch(name) and not (
                    client == "js" and name == AUDIT_TYPES):
                continue
            if name == "LICENSE":
                name = client + "/LICENSE"
            require(member.name.startswith(prefix) and member.isfile() and name not in result
                    and 0 < member.size <= MAX_FILE, "invalid SDK source member")
            with archive.extractfile(member) as reader:
                raw = reader.read(MAX_FILE + 1)
            require(len(raw) == member.size, "SDK source truncated")
            result[name] = raw
    require(len(result) == {"python": 193, "js": 64}[client], "client file membership changed")
    return result


def capture(directory: Path, local: list[Path] | None = None) -> None:
    files, sources = {}, {}
    for i, (client, (revision, sha)) in enumerate(PINS.items()):
        url = f"https://codeload.github.com/scaleway/scaleway-sdk-{client}/tar.gz/{revision}"
        raw = read_bounded_bytes(local[i], client, MAX_COMPRESSED) if local else fetch(url, MAX_COMPRESSED)
        files.update(select(client, raw))
        sources[client] = dict(revision=revision, archive_sha256=sha, url=url)
    directory.mkdir()
    manifest = {}
    for name, raw in files.items():
        key = digest(raw)
        path = directory / (key + ".gz")
        if not path.exists():
            with path.open("xb") as target:
                target.write(gzip.compress(raw, mtime=0))
        manifest[name] = dict(sha256=key, size_bytes=len(raw))
    value = dict(sources=sources, files=manifest, format=1)
    with (directory / "index.json").open("xb") as index:
        index.write(canonical_bytes(value) + b"\n")


@lru_cache(maxsize=1)
def _index() -> dict:
    data = read_bounded_bytes(DIRECTORY / "index.json", "SDK evidence index", 128 * 1024)
    require(digest(data) == INDEX_SHA, "unreviewed SDK client index")
    return load_json(data)["files"]


def read_source(relative_path: str) -> str:
    """Return UTF-8 only from a named, bounded, digest-checked generated file."""
    entry = _index()[relative_path]
    key = entry["sha256"]
    require(re.fullmatch(r"[a-f0-9]{64}", key), "invalid SDK source digest")
    raw = read_bounded_bytes(DIRECTORY / (key + ".gz"), "SDK source", MAX_FILE * 2)
    with gzip.GzipFile(fileobj=BytesIO(raw)) as handle:
        payload = handle.read(MAX_FILE + 1)
    require(len(payload) == entry["size_bytes"] and len(payload) <= MAX_FILE
            and digest(payload) == key, "SDK source changed")
    return payload.decode("utf-8")


def routes(text: str, client: str) -> set[tuple[str, str]]:
    """Parse only the canonical generated request form for each pinned SDK."""
    if client == "js":
        rows = re.findall(r"method: '([A-Z]+)',\s*path: `(/[^`\n]{0,2048})`,", text)
        count = text.count("path: `")
        pattern = r"\$\{[^{}\n]{1,512}\}"
    else:
        rows = re.findall(r'self\._request\(\s*"([A-Z]+)",\s*f?"(/[^"\n]{0,2048})",', text)
        count = text.count("self._request(")
        pattern = r"\{[a-z0-9_]{1,128}\}"
    require(count == len(rows), "unparsed SDK request form")
    result = set()
    for method, path in rows:
        path = re.sub(pattern, "{arg}", path)
        require(method in {"GET", "POST", "PUT", "DELETE", "PATCH"} and "$" not in path
                and re.sub(r"\{arg\}", "", path).count("{") == 0, "invalid SDK template")
        result.add((method, validate_operation_path(path).replace("{arg}", "{}")))
    require(len(result) == len(rows), "duplicate client routes")
    return result


def read_routes() -> dict[str, set]:
    result = {client: set() for client in PINS}
    expected = {_["sha256"] + ".gz" for _ in _index().values()} | {"index.json"}
    for i, path in enumerate(DIRECTORY.iterdir()):
        require(i < 260 and path.name in expected, "unapproved SDK archive")
        expected.remove(path.name)
    require(not expected, "SDK files missing")
    for path in _index():
        text = read_source(path)
        if path.endswith(("/api.py", "/api.gen.ts")):
            key = "python" if path.endswith(".py") else "js"
            new = routes(text, key)
            require(not new.intersection(result[key]), "duplicate SDK URL across packages")
            result[key].update(new)
    for client in PINS:
        require(len(result[client]) == 1656, "SDK request count changed")
    return result


def live() -> int:
    status = 0
    for client, (reference, _) in PINS.items():
        url = f"https://api.github.com/repos/scaleway/scaleway-sdk-{client}/git/ref/heads/main"
        record = load_json(fetch(url, 65536))
        commit = record["object"]
        require(record["ref"] == "refs/heads/main" and commit["type"] == "commit"
                and re.fullmatch("[a-f0-9]{40}", commit["sha"]), "unexpected public SDK reference")
        if commit["sha"] != reference:
            print(f"Review Scaleway {client} SDK: {reference} -> {commit['sha']}")
            status = 1
    return status


INDEX_SHA = "e793b4068c06c97c1aa945f332b112e1159eabdf8e24ad565ce94800e3f0045a"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--capture", type=Path, help="new directory only; never overwrite")
    mode.add_argument("--fetch", action="store_true", help="compare live public GitHub SDK heads")
    parser.add_argument("--archives", type=Path, nargs=2, metavar=("PYTHON", "JS"))
    args = parser.parse_args()
    if args.archives and not args.capture:
        parser.error("--archives needs --capture")
    if args.capture:
        capture(args.capture, args.archives)
        return 0
    current = read_routes()
    print("Scaleway pinned SDK routes:", {c: len(rows) for c, rows in current.items()})
    return live() if args.fetch else 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError, EOFError, KeyError, TypeError, tarfile.TarError) as error:
        sys.exit(f"SDK client verification failed: {error}")
