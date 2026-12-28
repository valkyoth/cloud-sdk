"""Non-executing, fail-closed discovery of the reviewed Scaleway docs layout."""

from html.parser import HTMLParser
import json
from pathlib import Path
import re
import subprocess
import sys

from scaleway_source_fetch import InventoryError, MAX_SOURCE

ORIGIN = "https://www.scaleway.com"
INDEX = ORIGIN + "/en/developers/api"
VERSION = r"v[1-9][0-9]*(?:(?:alpha|beta)[1-9][0-9]*)?"
SPEC = re.compile(rf"openapi/openapi/scaleway\.([a-z0-9_]+)\.({VERSION})\.([A-Za-z0-9]+)\.yml")
STRING = r"""(?:`[^`\\${}\x00-\x1f]*`|"[^"\\${}\x00-\x1f]*"|'[^'\\${}\x00-\x1f]*')"""
PAIR = rf"[A-Za-z][A-Za-z0-9]*:{STRING}"
OBJECT = rf"\{{{PAIR}(?:,{PAIR})*\}}"
ROUTE = re.compile(r"/api/[a-z0-9_-]+(?:/[a-z0-9_-]+)*/?")
FILE_INPUT = re.compile(r"""type:(?:`file`|"file"|'file'),input:\[""")
INPUT_ROUTE = re.compile(rf"\],path:({STRING})")
SCHEMA_INPUT = re.compile(rf"\{{path:({STRING}),label:({STRING}),input:({STRING})\}}")
PROCESSED_INPUT = re.compile(
    rf"\{{path:({STRING}),version:({STRING}),downloadUrl:({STRING}),label:({STRING}),"
    rf"input:({STRING}),hasUntaggedOperations:![01],tagPages:\[(?:{STRING}(?:,{STRING})*)?\]\}}"
)


class IndexParser(HTMLParser):
    def __init__(self) -> None:
        super().__init__()
        self.scripts: list[str] = []
        self.routes: set[str] = set()

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        attributes = dict(attrs)
        if len(attributes) != len(attrs):
            raise InventoryError("duplicate index HTML attribute")
        if tag == "script" and attributes.get("type") == "module":
            source = attributes.get("src", "")
            if not isinstance(source, str) or not re.fullmatch(
                r"/en/developers/assets/entry\.client-[A-Za-z0-9_-]+\.js", source
            ):
                raise InventoryError("unreviewed index module script")
            self.scripts.append(ORIGIN + source)
        if tag == "a":
            href = (attributes.get("href") or "").removeprefix(ORIGIN + "/").removeprefix("/")
            prefix = "en/developers/api/"
            if href.startswith(prefix):
                route = href.removeprefix(prefix).split("#")[0].rstrip("/")
                if route:
                    self.routes.add("/api/" + route)


def bounded_discovery(kind: str, raw: bytes, navigation: set[str], timeout: float = 30):
    if len(raw) > MAX_SOURCE or len(navigation) > 256:
        raise InventoryError("discovery input exceeds bounds")
    payload = json.dumps([kind, raw.decode("utf-8"), sorted(navigation)]).encode()
    if len(payload) > MAX_SOURCE * 6 + 65536:
        raise InventoryError("discovery message exceeds bounds")
    try:
        result = subprocess.run(
            [sys.executable, str(Path(__file__).with_name("scaleway_discovery_worker.py"))],
            input=payload, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            timeout=timeout, check=True,
        )
    except (OSError, subprocess.SubprocessError):
        raise InventoryError("bounded discovery failed or exceeded deadline") from None
    if len(result.stdout) > MAX_SOURCE * 6:
        raise InventoryError("discovery output exceeds bounds")
    return json.loads(result.stdout)


def index_sources(raw: bytes) -> tuple[str, set[str], str]:
    script, routes, build = bounded_discovery("index", raw, set())
    return script, set(routes), build


def discover(raw: bytes, navigation: set[str]) -> list[dict]:
    return bounded_discovery("catalog", raw, navigation)


def parse_index(raw: bytes) -> tuple[str, set[str], str]:
    text = raw.decode("utf-8")
    parser = IndexParser()
    parser.feed(text)
    parser.close()
    if len(parser.scripts) != 1 or not parser.routes:
        raise InventoryError("index script or navigation discovery incomplete")
    builds = set(re.findall(r"v1\.[0-9]+\.[0-9]+", text))
    if len(builds) != 1:
        raise InventoryError("ambiguous documentation build")
    return parser.scripts[0], parser.routes, builds.pop()


def registry_inputs(text: str):
    cursor = 0
    while marker := FILE_INPUT.search(text, cursor):
        start = marker.end()
        end = text.find("],path:", start, start + 1024 * 1024)
        if end == -1 or FILE_INPUT.search(text, start, end):
            raise InventoryError("incomplete or oversized schema input registry")
        trailer = INPUT_ROUTE.match(text, end, end + 1024)
        if not trailer:
            raise InventoryError("incomplete schema input route")
        route = trailer[1][1:-1]
        if not ROUTE.fullmatch(route):
            raise InventoryError("invalid schema input route")
        yield text[start:end], route
        cursor = trailer.end()


def check_registries(text: str, records: list[dict]) -> None:
    """Consume whole literal arrays. Never dereference a JS-provided download URL."""
    expected = {(r["route"], r["version"]): r["specFile"] for r in records if "href" not in r}
    original, processed = set(), set()
    for values, route in registry_inputs(text):
        cursor = 0
        while True:
            match = SCHEMA_INPUT.match(values, cursor)
            if match:
                version, label, file = (s[1:-1] for s in match.groups())
                seen = original
            else:
                match = PROCESSED_INPUT.match(values, cursor)
                if not match:
                    raise InventoryError("unknown schema input registry grammar")
                version, declared, url, label, asset = (s[1:-1] for s in match.groups())
                file = expected.get((route, version))
                if (not file or version != declared
                        or url != f"/en/developers{route.rstrip('/')}/{version}/schema.yml"
                        or not asset.endswith("-" + file.split("/")[-1] + ".js")):
                    raise InventoryError("processed schema registry disagrees with catalog")
                seen = processed
            key = (route, version)
            if key in seen or file != expected.get(key) or not label:
                raise InventoryError("duplicate or inconsistent schema input")
            seen.add(key)
            if match.end() == len(values):
                break
            if values[match.end()] != ",":
                raise InventoryError("invalid schema input delimiter")
            cursor = match.end() + 1
    if (original != expected.keys() or (processed and processed != expected.keys())
            or text.count("downloadUrl:") != len(processed)):
        raise InventoryError("schema registry and catalog disagree")


def parse_catalog(raw: bytes, navigation: set[str]) -> list[dict]:
    text = raw.decode("utf-8")
    # Only accept the flat literal catalog grammar; never evaluate JavaScript.
    starts = list(re.finditer(rf"=\[\{{category:{STRING},(?:label|group):", text))
    if len(starts) != 1:
        raise InventoryError("missing or ambiguous docs catalog")
    start = starts[0].start() + 1
    match = re.match(rf"\[{OBJECT}(?:,{OBJECT})*\]", text[start:])
    if match is None:
        raise InventoryError("catalog literal grammar changed")
    records = []
    identities = set()
    catalog = match.group()
    for obj in re.findall(OBJECT, catalog):
        pairs = re.findall(rf"([A-Za-z][A-Za-z0-9]*):({STRING})", obj)
        entry = {key: value[1:-1] for key, value in pairs}
        if len(entry) != len(pairs) or set(entry) - {
            "category", "label", "group", "route", "specFile", "visibility", "href", "badge"
        }:
            raise InventoryError("duplicate or unknown catalog field")
        if not {"category", "label", "route", "specFile"} <= entry.keys():
            raise InventoryError("catalog entry missing required fields")
        spec = SPEC.fullmatch(entry["specFile"])
        if spec is None or not ROUTE.fullmatch(entry["route"]):
            raise InventoryError("malformed catalog version or route")
        if entry.get("visibility", "public") not in {"public", "unlisted"}:
            raise InventoryError("unknown catalog visibility")
        family, version, interface = spec.groups()
        identity = (entry["route"].rstrip("/"), version)
        if identity in identities:
            raise InventoryError("duplicate catalog route/version")
        identities.add(identity)
        entry.update(family=family, version=version, interface=interface)
        records.append(entry)
    if not records or len(records) > 256 or text.count("specFile:") != len(records):
        raise InventoryError("catalog entry count outside bounds")
    routes = {row["route"].rstrip("/") for row in records}
    versioned = {f"{route}/{version}" for route, version in identities}
    missing = navigation - routes - versioned - {"/api/quickstart"}
    if missing:
        raise InventoryError(f"navigation routes absent from catalog: {sorted(missing)}")
    check_registries(text, records)
    return records
