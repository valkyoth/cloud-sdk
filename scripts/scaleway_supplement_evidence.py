#!/usr/bin/env python3
"""Offline C76 evidence: distinguish guest HTTP and SCIM provisioning from control calls."""

from __future__ import annotations

import argparse
import json
import re
import sys
import zlib

from check_scaleway_inventory import Sources
from scaleway_inventory import load_json, operations, parse_schema
from scaleway_sdk_surface import DIRECTORY, RAW, REVISION, SDK, read, requests, require

GUEST = "api/instance/v1/instance_metadata_sdk.go"
GUEST_SHA = "eb650268790c50f04dc80e0db7b24c6d35c3b9cdd5a53bb681b18932c2b16f18"
IAM = "iam/v1alpha1"
INSTANCE = "instance/v1"
SCHEMAS = {
    IAM: "6d680cf8cccad34dd869519db0855ce4c8ac5e993771b1132285522fb75f28d6",
    INSTANCE: "c4b9c551f20f3f800efc12f131f9ea72e938bc864a6e338077649509a838133a",
}
SCIM = {
    "GetOrganizationScim", "EnableOrganizationScim", "DeleteScim",
    "ListScimTokens", "GetScimToken", "CreateScimToken", "DeleteScimToken",
}
GUEST_CALLS = {
    "GetMetadata": ("GET", "/conf?format=json", "Metadata"),
    "ListUserData": ("GET", "/user_data?format=json", "UserData"),
    "GetUserData": ("GET", "/user_data/{key}", "bytes"),
    "SetUserData": ("PATCH", "/user_data/{key}", "discarded"),
    "DeleteUserData": ("DELETE", "/user_data/{key}", "discarded"),
}


def archived(reader: Sources, records: list, url: str, digest: str) -> bytes:
    """Require the reviewed file in the existing lock, not just a matching loose blob."""
    matches = [r for r in records if r["url"] == url]
    require(len(matches) == 1 and matches[0]["sha256"] == digest, "missing or changed evidence pin")
    return reader.get(url, matches[0])


def guest_methods(source: str) -> list[dict]:
    """Account for the two pinned Go call shapes, not a general Go grammar."""
    require(0 < len(source) <= 32_768, "guest source length")
    functions = {}
    for match in re.finditer(r"^func \(meta \*MetadataAPI\) (\w+)\(.*?^}", source, re.M | re.S | re.ASCII):
        name = match[1]
        require(name not in functions, "duplicate metadata method")
        functions[name] = (source.count("\n", 0, match.start()) + 1, match[0])
    names = set(GUEST_CALLS)
    helpers = {"getMetadataURLWithContext", "tryUserDataRequest"}
    require(functions.keys() == names | {n + "WithContext" for n in names} | helpers
            and source.count("func (meta *MetadataAPI)") == len(functions), "unreviewed guest method")
    require(not requests(source) and source.count("http.NewRequestWithContext(") == 3,
            "guest request construction changed")

    _, probe = functions["getMetadataURLWithContext"]
    _, helper = functions["tryUserDataRequest"]
    require("http.MethodGet, url," in probe and "metadataAPIv4, metadataAPIv6" in probe,
            "address selection changed")
    require('if key != "" {\n\t\turl += "/user_data/" + key\n\t} else {\n'
            '\t\turl += "/user_data?format=json"' in helper
            and "http.NewRequestWithContext(\n\t\tctx,\n\t\tmethod,\n\t\turl,\n\t\tbytes.NewBuffer(value)," in helper
            and 'request.Header.Set("Content-Type", "text/plain")' in helper
            and "resp.StatusCode != http.StatusOK" in helper
            and "body, err = io.ReadAll(resp.Body)" in helper, "user-data helper changed")

    result = []
    for name, (verb, path, reply) in GUEST_CALLS.items():
        method = name + "WithContext"
        line, body = functions[method]
        alias, wrapper = functions[name]
        require(f"// Deprecated: use {method} instead" in source
                and f"return meta.{method}(" in wrapper, "wrapper changed: " + name)
        if name == "GetMetadata":
            require(f'http.MethodGet,\n\t\tmeta.getMetadataURLWithContext(ctx)+"{path}",' in body
                    and "resp.StatusCode != http.StatusOK" in body
                    and "metadata := &Metadata{}" in body
                    and "json.NewDecoder(resp.Body).Decode(metadata)" in body, "metadata GET changed")
        else:
            key = "key" if "{key}" in path else '""'
            value = "value" if verb == "PATCH" else '[]byte("")'
            call = f"meta.tryUserDataRequest(ctx, http.Method{verb.title()}, {key}, {value}, port)"
            require(body.count(call) == 1 and (key != "key" or 'if key == ""' in body),
                    "user-data call changed: " + name)
            if reply == "UserData":
                require("userdata := &UserData{}" in body and "json.Unmarshal(body, userdata)" in body,
                        "user-data list changed")
            elif reply == "bytes":
                require("return body, nil" in body, "user-data GET changed")
            else:
                require("_, retry, err := " + call in body, "write result changed")
        result.append(dict(name=method, line=line, wrapper=name, wrapper_line=alias, method=verb,
                           path=path, request="bytes" if verb == "PATCH" else None,
                           status=200, response=reply))
    return result


def guest_fields(source: str) -> dict:
    """Inventory declarations local to the pinned file, including anonymous structs."""
    require(0 < len(source) <= 32_768, "guest source length")
    models = {}
    for match in re.finditer(r"^type (UserData|MetadataIP|Metadata) struct \{\n(.*?)^}", source, re.M | re.S):
        require(match[1] not in models, "duplicate guest model")
        lines = enumerate(match[2].splitlines(), source.count("\n", 0, match.start()) + 2)
        models[match[1]] = _fields(lines, 0)[0]
    require(models.keys() == {"UserData", "MetadataIP", "Metadata"}, "missing guest response model")
    return models


def _fields(lines, depth: int) -> tuple[dict, str]:
    require(depth <= 2, "unexpected nested model")
    fields = {}
    for line, raw in lines:
        text = raw.strip()
        if text.startswith("//"):
            continue
        if text.startswith("}"):
            require(depth and fields, "unexpected struct close")
            return fields, text[1:].strip()
        match = re.fullmatch(r"([A-Z]\w*)\s+((?:\[\]|map\[string\])?\w+)(.*)", text, re.ASCII)
        require(match, "unexpected Go field at line " + str(line))
        name, kind, tag = match.groups()
        entry = dict(name=name, type=kind, line=line)
        tag = tag.strip()
        if tag == "{":
            require(kind.endswith("struct"), "unexpected compound field")
            entry["fields"], tag = _fields(lines, depth + 1)
        if tag:
            label = re.fullmatch(r'`json:"([a-z0-9_]+)(,omitempty)?"`', tag)
            require(label, "unexpected JSON tag at line " + str(line))
            key = label[1]
            entry["omitempty"] = bool(label[2])
        else:
            require(name == "FileSystems" and kind == "[]struct", "unreviewed untagged field")
            key = name
        require(key not in fields, "duplicate guest field")
        fields[key] = entry
    require(not depth and fields, "incomplete guest model")
    return fields, ""


def remote_rows(product: str, schema: dict) -> dict:
    """Only management operations have ledger IDs. Do not invent provisioning routes."""
    require(product in SCHEMAS, "unreviewed control product")
    family, version = product.split("/")
    rows = operations(dict(family=family, version=version), schema)
    if product == IAM:
        selected = [r for r in rows if "scim" in (r["operation_id"] + r["path"]).lower()]
        require({r["operation_id"] for r in selected} == SCIM, "SCIM management set changed")
        models = schema["components"]["schemas"]
        for name, keys in {
            "Scim": {"srn", "id", "created_at"},
            "ScimToken": {"id", "scim_id", "created_at", "expires_at", "srn"},
            "CreateScimTokenResponse": {"token", "bearer_token"},
        }.items():
            node = models["scaleway.iam.v1alpha1." + name]
            require(node["properties"].keys() == keys, "review SCIM handoff fields: " + name)
    else:
        selected = [r for r in rows if "/user_data" in r["path"]]
        expected = {verb + "ServerUserData" for verb in ("Get", "List", "Set", "Delete")}
        require({r["operation_id"] for r in selected} == expected, "remote user-data set changed")
    result = {}
    for row in selected:
        method, path = row["method"], row["path"]
        owner = 16 if product == IAM else (18 if method == "GET" else 19)
        statuses = list(schema["paths"][path][method.lower()]["responses"])
        result[product + "/Api/" + row["operation_id"]] = dict(
            method=method, path=path, owner=owner, responses=statuses,
        )
    return result


def check_comparison(report: dict, expected: dict) -> None:
    """A missing generated Go match does not turn a remote call into a guest call."""
    require(report["files"][GUEST] == {"count": 0, "routes": []}, "review generated guest coverage")
    only = {INSTANCE + "/Api/" + name for name in ("GetServerUserData", "SetServerUserData")}
    seen = set()

    def account(row: dict, generated: bool) -> None:
        key = "/".join(row[k] for k in ("family", "version", "interface", "operation_id"))
        if key in expected:
            require(key not in seen and generated == (key not in only)
                    and row["disposition"] == "supported"
                    and all(row[k] == expected[key][k] for k in ("method", "path")),
                    "Go comparison changed: " + key)
            seen.add(key)

    for row in report["catalog_only"]:
        account(row, False)
    for file in ("api/iam/v1alpha1/iam_sdk.go", "api/instance/v1/instance_sdk.go"):
        for route in report["files"][file]["routes"]:
            if route["scope"] == "catalog-supported":
                account(route["catalog"], True)
    require(seen == expected.keys(), "missing Go comparison row")


def check_ledger(rows, expected: dict) -> None:
    """Compare the reviewed control subset; flag any new SCIM or guest route for review."""
    seen = set()
    for row in rows:
        key, path = row["id"], row["path"]
        if key not in expected:
            require(isinstance(key, str) and isinstance(path, str), "invalid ledger identity")
            if row["disposition"] == "supported":
                root = path.partition("?")[0].removeprefix("/").partition("/")[0]
                require("scim" not in (key + path).lower()
                        and root not in {"conf", "user_data"}
                        and not (key.startswith(INSTANCE + "/") and "/user_data" in path),
                        "review additional provisioning or metadata surface")
            continue
        require(key not in seen, "duplicate control row: " + key)
        seen.add(key)
        require(row["disposition"] == "supported" and row["authority"] == "api.scaleway.com"
                and row["auth"] == "X-Auth-Token" and row.get("stability") is None
                and row["required_modes"] == ["blocking", "send", "local"]
                and all(row[name] == value for name, value in expected[key].items()),
                "remote control binding changed: " + key)
    require(seen == expected.keys(), "missing remote control row")


def evidence() -> dict:
    """Reopen only committed archives. No capture, address discovery or live mode."""
    catalog = load_json(read(DIRECTORY / "inventory.json"))
    manifest = load_json(read(SDK / "sources.json"))
    report = load_json(read(SDK / "routes.json"))
    require(catalog["sdk_revision"] == manifest["revision"] == report["revision"] == REVISION,
            "inconsistent SDK revisions")
    source = archived(Sources(SDK), manifest["sources"], RAW + GUEST, GUEST_SHA).decode()
    data = {"sdk_revision": REVISION, "guest_sha256": GUEST_SHA,
            "guest_methods": guest_methods(source), "guest_models": guest_fields(source),
            "schema_sha256": SCHEMAS, "remote_control": {}}
    reader = Sources(DIRECTORY)
    for product, digest in SCHEMAS.items():
        url = f"https://www.scaleway.com/en/developers/api/{product}/schema.yml"
        schema = parse_schema(archived(reader, catalog["sources"], url, digest))
        data["remote_control"].update(remote_rows(product, schema))
    check_comparison(report, data["remote_control"])
    lines = read(DIRECTORY / "contracts.jsonl").splitlines()
    check_ledger((load_json(line) for line in lines), data["remote_control"])
    return data


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--json", action="store_true", help="include method and field declarations")
    args = parser.parse_args()
    try:
        report = evidence()
    except (OSError, EOFError, ValueError, TypeError, KeyError, RecursionError, zlib.error) as error:
        print(f"Scaleway supplemental evidence: {ascii(str(error))[:300]}", file=sys.stderr)
        return 1
    if args.json:
        print(json.dumps(report, indent=2, sort_keys=True))
    else:
        print(f"{len(report['guest_methods'])} guest methods outside generated coverage; "
              f"{len(report['remote_control'])} remote control contracts checked. "
              "No guest or IdP provisioning support inferred.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
