#!/usr/bin/env python3
"""Replay pinned Scaleway Go SDK routes and the experimental Artifact Registry contract."""

from __future__ import annotations

import argparse
from collections import Counter
import gzip
from itertools import islice
from pathlib import Path
import re
import subprocess
import sys
import zlib

from check_scaleway_inventory import Sources
from provider_drift_model import canonical_bytes, canonical_sha256, read_bounded_bytes
from scaleway_inventory import check_references, load_json, operations, parse_schema, sdk_families
from scaleway_path import validate_operation_path
from scaleway_source_fetch import InventoryError, MAX_SOURCE

DIRECTORY = Path(__file__).resolve().parents[1] / "provider-drift/scaleway"
SDK = DIRECTORY / "sdk"
REVISION = "38737a87b19ff8b28890d249267979fbbcd2b663"
REPO = "https://api.github.com/repos/scaleway/scaleway-sdk-go"
TREE = {"url": f"{REPO}/git/trees/{REVISION}?recursive=1", "size_bytes": 102974,
        "sha256": "fec7815ca4713c5ae47bf5c6c58b90908b3b5dc16b8ff9e7e0f812d5cd175cf4"}
RAW = f"https://raw.githubusercontent.com/scaleway/scaleway-sdk-go/{REVISION}/"
ART = "api/artifactregistry/v1alpha1/artifactregistry_sdk.go"
RESELLER = {"url": "https://www.scaleway.com/en/developers/api/reseller/v1/schema.yml",
            "size_bytes": 26333, "sha256": "a506856983c5b86e29353faececaa78fa0081e43b3f3b4f7cbd516d406abbf07"}
RELEASE = "https://github.com/scaleway/scaleway-sdk-go/releases/tag/v1.44.0"


def require(condition: object, message: str) -> None:
    if not condition:
        raise InventoryError(message)


def read(path: Path) -> bytes:
    return read_bounded_bytes(path, path.name, MAX_SOURCE)


def write(path: Path, data: bytes) -> None:
    with path.open("xb") as handle:
        handle.write(data)


def generated(tree: dict) -> list[dict]:
    """Accept only regular generated Go blobs in the pinned, complete C1 tree."""
    sdk_families(tree)
    require(tree["sha"] == REVISION, "wrong SDK tree revision")
    files = [f for f in tree["tree"] if f["path"].startswith("api/") and f["path"].endswith("_sdk.go")]
    require(len(files) == 65, "generated SDK file count changed")
    for f in files:
        require(f["mode"] == "100644" and f["type"] == "blob" and re.fullmatch("[a-f0-9]{40}", f["sha"])
                and type(f["size"]) is int and 0 < f["size"] <= MAX_SOURCE, "invalid SDK blob")
    return sorted(files, key=lambda f: f["path"])


def check_release(raw: bytes) -> None:
    releases = load_json(raw)
    require(isinstance(releases, list) and 0 < len(releases) <= 100, "invalid SDK releases")
    tags = [r for r in releases if r["tag_name"] == "v1.44.0"]
    require(len(tags) == 1 and tags[0]["draft"] is False and tags[0]["html_url"] == RELEASE
            and tags[0]["published_at"] == "2026-12-18T14:44:36Z" and isinstance(tags[0]["body"], str)
            and "public Artifact Registry API" in tags[0]["body"]
            and "api/artifactregistry/v1alpha1" in tags[0]["body"]
            and "API is in alpha" in tags[0]["body"], "missing public alpha release evidence")


def sources(control: dict, directory: Path, sdk: Path, history: Path | None = None) -> tuple[dict, dict]:
    """Verify all bytes; only a new capture with an explicit historical archive can fetch."""
    require(control["sdk_revision"] == REVISION and TREE in control["sources"], "C1 tree mismatch")
    files = generated(load_json(Sources(directory).get(TREE["url"], TREE)))
    capture = history is not None
    lock = sdk / "sources.json"
    if capture:
        sdk.mkdir()
        (sdk / "sources").mkdir()
    else:
        require(not sdk.is_symlink() and not (sdk / "sources").is_symlink(), "linked SDK directory")
    records = [] if capture else load_json(read(lock))["sources"]
    require(capture or (isinstance(records, list) and len(records) == len(files) + 1
                        and all(isinstance(r, dict) for r in records)), "SDK source inventory mismatch")
    historical = Sources(history if capture else sdk).get(RESELLER["url"], RESELLER)
    if capture:
        write(sdk / "sources" / (RESELLER["sha256"] + ".gz"), gzip.compress(historical, mtime=0))
    reader = Sources(sdk, capture=capture)
    check_release(reader.get(REPO + "/releases", None if capture else records[0]))
    result = {}
    for i, blob in enumerate(files, 1):
        path = blob["path"]
        raw = reader.get(RAW + path, None if capture else records[i])
        oid = subprocess.run(["git", "hash-object", "--no-filters", "--stdin"], input=raw,
                             stdout=subprocess.PIPE, timeout=5, check=True).stdout.strip().decode("ascii")
        require(len(raw) == blob["size"] and oid == blob["sha"], "SDK blob mismatch: " + path)
        result[path] = raw.decode("utf-8")
    expected = {r["sha256"] + ".gz" for r in [*reader.records, RESELLER]}
    archives = islice((sdk / "sources").iterdir(), len(expected) + 1)
    require({path.name for path in archives} == expected, "untracked or missing SDK archives")
    manifest = canonical_bytes(dict(format=1, revision=REVISION, tree=TREE, historical=RESELLER,
                                    sources=reader.records)) + b"\n"
    if capture:
        write(lock, manifest)
    else:
        require(read(lock) == manifest, "noncanonical or altered SDK source inventory")
    return result, parse_schema(historical)


def snake(name: str) -> str:
    return re.sub(r"([a-z0-9])([A-Z])", r"\1_\2", name).lower()


def template(expression: str) -> str:
    path = ""
    for term in expression.split(" + "):
        if re.fullmatch(r'"[^"\\{}]*"', term):
            path += term[1:-1]
        else:
            field = re.fullmatch(r"fmt\.Sprint\(req\.([A-Za-z0-9_]+)\)", term)
            require(field, "unsupported SDK path expression")
            path += "{" + snake(field[1]) + "}"
    return validate_operation_path(path)


def requests(text: str) -> list[tuple[dict, str]]:
    """Read only the pinned generator's straight-line request literals, never execute Go."""
    result = []
    pos = 0
    line = 1
    for func in re.finditer(r"^func \(s \*(\w+)\) (\w+)\(.*?^}", text, re.M | re.S | re.ASCII):
        body = func[0]
        if "scw.ScalewayRequest{" not in body:
            continue
        match = re.search(r'^\tscwReq := &scw\.ScalewayRequest\{\n\t\tMethod: "(GET|POST|DELETE|PATCH|PUT)",'
                          r'\n\t\tPath:   ([^\n]+),\n(?:\t\tQuery:  query,\n)?\t\}$', body, re.M)
        require(match and body.count("s.client.Do(scwReq,") == 1, "unknown SDK request layout")
        offset = func.start() + match.start(2)
        line += text.count("\n", pos, offset)
        pos = offset
        result.append((dict(receiver=func[1], operation_id=func[2], line=line,
                            method=match[1], path=template(match[2])), body))
    require(len(result) == text.count("scw.ScalewayRequest{") == text.count("s.client.Do(scwReq,")
            and 2 * len(result) == len(re.findall(r"^\s+(?:Path|Method):\s+", text, re.M)),
            "unaccounted SDK requests")
    return result


def key(op: dict) -> tuple[str, str]:
    return op["method"], re.sub(r"\{[^{}]+\}", "{}", validate_operation_path(op["path"]))


def reseller(schema: dict, catalog: dict) -> list[dict]:
    require("deprecated and is replaced by the [Partner API]" in schema["info"]["description"],
            "missing Reseller deprecation")
    rows = operations(dict(version="v1", family="reseller"), schema, allow_unassigned=True)
    require(len(rows) == 8, "historical Reseller operations changed")
    for row in rows:
        require(key(row) not in catalog, "Reseller is back in catalog")
        row.pop("owner_candidates")
        row["scope"] = "superseded"
        if row["operation_id"] == "ListConsumptions":
            row["review"] = "billing/v2beta1 (not a Partner alias)"
        else:
            method, path = key(row)
            partner = catalog.get((method, path.replace("/reseller/", "/partner/", 1)))
            require(partner and partner["operation_id"] == row["operation_id"], "Partner successor changed")
            row["successor"] = partner["path"]
    return rows


def compare(control: dict, files: dict, historical: dict) -> dict:
    """Compare HTTP shapes, preserving original catalog status and every unmatched route."""
    catalog = {}
    for entry in control["entries"]:
        require(entry["family"] not in {"artifactregistry", "artifact_registry"},
                "Artifact Registry catalog entry needs reconciliation")
        for op in entry["operations"]:
            require(key(op) not in catalog, "ambiguous catalog route")
            catalog[key(op)] = dict(family=entry["family"], version=entry["version"], interface=entry["interface"],
                                    disposition=entry["disposition"], path=op["path"], method=op["method"],
                                    operation_id=op["operation_id"])
    retired = reseller(historical, catalog)
    resource = "api/resource/v1/resource_sdk.go"
    require(re.findall(r"^type (.+)$", files[resource], re.M) == ["ResourceType string"]
            and "ResourceType resource_v1.ResourceType" in files["api/audit_trail/v1alpha1/audit_trail_sdk.go"],
            "Resource model evidence changed")
    require("// Deprecated: NewAPI" in files["api/lb/v1/lb_sdk.go"], "missing regional LB deprecation")
    seen, counts, report = set(), Counter(), {}
    for path, text in files.items():
        rows = []
        for row, _ in requests(text):
            wire = key(row)
            require(wire not in seen and not wire[1].startswith("/reseller/"), "duplicate or retired SDK route")
            seen.add(wire)
            match = catalog.pop(wire, None)
            if path == ART:
                require(not match, "Artifact Registry now in catalog; reconcile before supplementing")
                scope = "public-experimental"
            elif path == "api/lb/v1/lb_sdk.go" and wire[1].startswith("/lb/v1/regions/{}/"):
                require(not match and row["receiver"] == "API", "unexpected regional LB match")
                scope = "deprecated-regional"
            elif match:
                row["catalog"] = match
                scope = "catalog-" + match["disposition"]
            else:
                scope = "unresolved"
            counts[scope] += 1
            rows.append(row | dict(scope=scope))
        report[path] = dict(routes=rows, count=len(rows))
    require(not report[resource]["routes"] and len(seen) == 1657 and counts["deprecated-regional"] == 53
            and counts["public-experimental"] == 18, "pinned route classification changed")
    report[resource]["model"] = "ResourceType (Audit Trail)"
    return dict(format=1, revision=REVISION, control_sha256=canonical_sha256(control), counts=dict(counts),
                sdk_only_candidates=control["sdk_only_candidates"], files=report, release=RELEASE,
                catalog_only=[catalog[k] for k in sorted(catalog)], superseded_reseller=retired)


def enumerations(text: str) -> dict:
    """Cross-check String() defaults and Values() against generated enum constants."""
    result = {}
    for name in re.findall(r"^type (\w+) string$", text, re.M):
        constants = re.findall(r'^\t(\w+)\s+= ' + name + r'\("([a-z0-9_]+)"\)$', text, re.M)
        default = re.search(r"func \(enum " + name + r"\) String\(\) string \{[^}]*return string\((\w+)\)", text)
        listed = re.search(r"return \[\]" + name + r"\{([^}]+)}", text)
        values = [value for _, value in constants]
        require(constants and default and default[1] in dict(constants) and listed and name not in result
                and values == re.findall(r'"([^"]+)"', listed[1]) and len(set(values)) == len(values),
                "inconsistent SDK enum: " + name)
        result[name] = dict(type="string", enum=values, default=dict(constants)[default[1]])
    require(len(result) == 9, "missing Artifact Registry enums")
    return result


def ref(name: str) -> dict:
    return {"$ref": "#/components/schemas/" + name}


def shape(kind: str, enums: dict, request: bool) -> dict:
    if kind in enums:
        return dict(enums[kind])
    if kind in ("scw.Region", "string", "*string", "*time.Time"):
        node = dict(type=["string", "null"] if kind.startswith("*") and not request else "string")
        if kind == "*time.Time":
            node["format"] = "date-time"
        return node
    if kind in ("*int32", "*uint32", "uint64", "scw.Size"):
        fmt = "uint64" if kind == "scw.Size" else kind.lstrip("*")
        low, high = {"int32": (-2**31, 2**31 - 1), "uint32": (0, 2**32 - 1), "uint64": (0, 2**64 - 1)}[fmt]
        return dict(type="integer", format=fmt, minimum=low, maximum=high)
    if kind == "[]string":
        return dict(type="array", items=dict(type="string"))
    if kind in ("[]*Artifact", "[]*Namespace", "[]*Registry", "[]*Repository"):
        return dict(type="array", items=ref(kind[3:]))
    raise InventoryError("unreviewed Go wire type: " + kind)


def structures(text: str) -> dict:
    enums = enumerations(text)
    result = {}
    for name, body in re.findall(r"^type (\w+) struct \{\n(.*?)^}", text, re.M | re.S):
        if name in {"API", "WaitForRegistryRequest", "WaitForNamespaceRequest"}:
            continue
        fields, comments = {}, []
        for line in body.splitlines():
            if not line:
                continue
            if line.startswith("\t// "):
                comments.append(line[4:])
                continue
            field = re.fullmatch(r'\t(\w+)\s+(\S+) \x60json:"(-|[a-z_]+)(,omitempty)?"\x60', line)
            require(field and field[1] not in fields, "unrecognized or duplicate field in " + name)
            go, kind, wire, omit = field.groups()
            node = shape(kind, enums, name.endswith("Request"))
            if comments:
                node["description"] = " ".join(comments)
                comments.clear()
            node.update({"x-go-field": go, "x-go-type": kind, "x-go-json": wire + (omit or "")})
            fields[go] = (wire, bool(omit), node)
        require(name not in result and fields, "empty or duplicate struct: " + name)
        result[name] = fields
    require(len(result) == 26 and sum(map(len, result.values())) == text.count('\x60json:'),
            "incomplete Artifact Registry field projection")
    return result


def json_object(fields: dict, request: bool) -> dict:
    props, required = {}, []
    for wire, omit, node in fields.values():
        require(wire != "-" and wire not in props, "invalid or duplicate JSON field")
        props[wire] = node
        if request and not omit:
            required.append(wire)
    result = dict(type="object", properties=props)
    if required:
        result["required"] = required
    return result


def media(schema: dict) -> dict:
    return {"application/json": {"schema": schema}}


def artifact_operation(route: dict, body: str, fields: dict) -> dict:
    """Use actual request bindings, not JSON tags, to separate path, query and body."""
    name = route["operation_id"]
    require(f" {name}(req *{name}Request," in body, "unexpected request signature")
    params, pending = [], dict(fields)
    op = {"operationId": name, "parameters": params, "security": [{"scaleway": []}],
          "x-go-request": name + "Request", "x-scaleway-stage": "public-experimental",
          "x-go-config-defaults": re.findall(r"s\.client\.GetDefault(\w+)\(\)", body)}
    for var in re.findall(r"\{(\w+)}", route["path"]):
        keys = [go for go in pending if snake(go) == var]
        require(len(keys) == 1 and f'if fmt.Sprint(req.{keys[0]}) == ""' in body, "unbound path field")
        wire, _, node = pending.pop(keys[0])
        require(wire == "-" and node["x-go-type"] == ("scw.Region" if var == "region" else "string"),
                "unexpected path field tag or type")
        node["minLength"] = 1
        if var == "region":
            node["enum"] = ["it-mil"]
        params.append({"name": var, "in": "path", "required": True, "schema": node})
    queries = re.findall(r'^\tparameter.AddToQuery\(query, "([a-z_]+)", req\.(\w+)\)$', body, re.M)
    require(len(queries) == body.count("parameter.AddToQuery(") == len({k for k, _ in queries})
            and bool(queries) == ("Query:  query," in body), "incomplete query binding")
    for var, go in queries:
        require(go in pending, "unbound query field")
        wire, _, node = pending.pop(go)
        require(wire in ("-", var), "query wire spelling changed")
        required = not node["x-go-type"].startswith("*") and "default" not in node
        param = {"name": var, "in": "query", "required": required, "schema": node}
        if node["type"] == "array":
            param.update(style="form", explode=True)
            node.update({"minItems": 1, "x-requirement-source": "client-nonempty-delete-selection"})
        params.append(param)
    if name == "ListRegistries":
        require({"project_id", "organization_id"} <= {k for k, _ in queries}, "missing scope selector")
        op["x-exactly-one-query"] = ["project_id", "organization_id"]
    require(bool(pending) == ("scwReq.SetBody(req)" in body) == (route["method"] in {"POST", "PATCH"})
            and body.count("scwReq.SetBody(") == int(bool(pending)),
            "unaccounted request fields or body")
    if pending:
        op["requestBody"] = dict(required=True, content=media(json_object(pending, True)))
    models = re.findall(r"^\tvar resp (\w+)$", body, re.M)
    response = dict(description="SDK success; exact HTTP status unspecified")
    if name == "DeleteArtifacts":
        require(not models and "s.client.Do(scwReq, nil, opts...)" in body, "unexpected delete response")
    else:
        require(len(models) == 1 and "s.client.Do(scwReq, &resp, opts...)" in body, "unknown SDK response")
        response["content"] = media(ref(models[0]))
    op["responses"] = {"2XX": response}
    return op


def project(text: str) -> tuple[dict, dict]:
    """Create one synthetic C3 entry and schema, not a purported provider OpenAPI file."""
    require("return []scw.Region{scw.RegionItMil}" in text and
            text.count("Precisely one of ProjectID, OrganizationID must be set.") == 2,
            "region or organization/project constraint changed")
    structs = structures(text)
    models = {k: json_object(v, False) for k, v in structs.items() if not k.endswith("Request")}
    paths = {}
    for route, body in requests(text):
        path, method = route["path"], route["method"].lower()
        item = paths.setdefault(path, {})
        require(path.startswith("/artifact-registry/v1alpha1/regions/{region}/") and route["receiver"] == "API"
                and method not in item, "unexpected Artifact Registry route")
        request = route["operation_id"] + "Request"
        require(request in structs, "missing request struct")
        item[method] = artifact_operation(route, body, structs[request])
    version = "v1alpha1"
    title = "Artifact Registry API (Go SDK projection)"
    scheme = {"type": "apiKey", "in": "header", "name": "X-Auth-Token"}
    schema = {"openapi": "3.1.0", "info": {"title": title, "version": version},
              "servers": [{"url": "https://api.scaleway.com"}], "paths": paths,
              "components": {"securitySchemes": {"scaleway": scheme}, "schemas": models},
              "x-source": RAW + ART, "x-release": RELEASE}
    check_references(schema)
    entry = dict(family="artifactregistry", version=version, interface="Api", label="Artifact Registry",
                 disposition="supported", reason="Public experimental API; access restricted",
                 schema_url=RAW + ART, schema_title=title)
    rows = operations(entry, schema, allow_unassigned=True)
    require(len(rows) == 18 and len(models) == 8, "incomplete Artifact Registry operation set")
    entry["operations"] = [row | dict(owner_candidates=[28]) for row in rows]
    return entry, schema


def replay(control: dict, directory: Path, sdk: Path, *, history: Path | None = None,
           output: Path | None = None) -> tuple[dict, dict, dict]:
    """Rebuild from source, then verify or exclusively create the two canonical projections."""
    if output is not None:
        require(history is None, "cannot capture and regenerate together")
        output.mkdir()
    files, historical = sources(control, directory, sdk, history)
    report = compare(control, files, historical)
    entry, schema = project(files[ART])
    report["supplement"] = entry
    report["schema_sha256"] = canonical_sha256(schema)
    for name, value in (("routes.json", report), ("artifact-registry.openapi.json", schema)):
        data = canonical_bytes(value) + b"\n"
        if history is not None or output is not None:
            write((output or sdk) / name, data)
        else:
            require(read(sdk / name) == data, "regenerated SDK projection differs: " + name)
    return entry, schema, report


def artifact_registry(control: dict, directory: Path = DIRECTORY, sdk: Path = SDK) -> tuple[dict, dict]:
    """Offline C3 hook: yield this pair once, after the catalog-derived schemas."""
    entry, schema, _ = replay(control, directory, sdk)
    return entry, schema


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--control", type=Path, default=DIRECTORY, help="directory with C1 inventory and sources")
    parser.add_argument("--sdk", type=Path, default=SDK, help="existing SDK bundle (also historical source for capture)")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--capture", type=Path, metavar="NEW_DIR", help="online: capture a complete new SDK bundle")
    mode.add_argument("--regenerate", type=Path, metavar="NEW_DIR", help="offline: emit the two derived files")
    args = parser.parse_args()
    try:
        control = load_json(read(args.control / "inventory.json"))
        _, _, report = replay(control, args.control, args.capture or args.sdk,
                              history=args.sdk if args.capture else None, output=args.regenerate)
        print(f"SDK {REVISION}: {len(report['files'])} files, {sum(report['counts'].values())} routes")
        for scope, count in sorted(report["counts"].items()):
            print(f"  {scope}: {count}")
        print(f"  catalog-only: {len(report['catalog_only'])}; resource/v1: model only; reseller/v1: superseded")
    except (OSError, EOFError, ValueError, TypeError, KeyError, RecursionError,
            zlib.error, subprocess.SubprocessError) as error:
        print(f"Scaleway SDK evidence: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
