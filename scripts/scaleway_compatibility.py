"""Project the reviewed compatibility matrices. Never promote upstream-only operations."""

from __future__ import annotations

import hashlib
import re

from scaleway_inventory import load_json
from scaleway_path import validate_operation_path
from scaleway_protocol_sources import VERSIONS
from scaleway_source_fetch import InventoryError


def require(condition: object, message: str) -> None:
    if not condition:
        raise InventoryError(message)


def table(line: str) -> list[str] | None:
    if not line.startswith("|"):
        return None
    require(line.endswith("|") and line.count("|") == 4, "malformed compatibility table")
    cells = [part.strip() for part in line[1:-1].split("|")]
    if all(re.fullmatch(r":?-+:?", cell) for cell in cells):
        return None
    return cells


def digest(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def aws_model(key: str, data: bytes) -> dict:
    model = load_json(data)
    meta = model["metadata"]
    require(meta["apiVersion"] == VERSIONS[key] and meta["endpointPrefix"] == key,
            "wrong compatibility model or version")
    require(meta["protocol"] == {"s3": "rest-xml", "sns": "query", "sqs": "json"}[key],
            "protocol changed")
    for action in model["operations"].values():
        for direction in ("input", "output"):
            if direction in action:
                require(action[direction]["shape"] in model["shapes"], "missing AWS shape")
    return model


def s3_rows(text: str, model: dict) -> list[dict]:
    aliases = {"GetService": "ListBuckets", "CreateMultipart": "CreateMultipartUpload",
               "ListMultipart": "ListMultipartUploads"}
    extras = {"OPTIONS object": ("OPTIONS", "/{Bucket}/{Key+}"), "POST object": ("POST", "/{Bucket}")}
    group = None
    rows = {}
    for number, line in enumerate(text.splitlines(), 1):
        line = line.strip()
        if line.startswith("## "):
            group = line[3:]
            require(group in {"Bucket operations", "Object operations"}, "unassigned S3 table")
        cells = table(line)
        if not cells or cells == ["Feature", "Description", "Status"]:
            continue
        label, detail, status = cells
        name = label.removeprefix("[").split("](", 1)[0].strip()
        require(group and status in {"supported", "deprecated", "in development"}
                and name and name not in rows and detail, "invalid or duplicate S3 operation")
        identifier = aliases.get(name, name)
        if name in extras:
            method, uri = extras[name]
        else:
            require(identifier in model["operations"], f"unmatched S3 operation: {name}")
            http = model["operations"][identifier]["http"]
            method, uri = http["method"], http["requestUri"]
        owner = 24 if group == "Bucket operations" else 25
        if any(word in name for word in ("Acl", "Policy", "Lock", "Retention", "Hold", "Encryption", "Website")):
            owner = 27
        if name.startswith("ListObject"):
            owner = 25
        if "Multipart" in name or "UploadPart" in name:
            owner = 26
        rows[name] = dict(name=name, standard=identifier, status=status, method=method, uri=uri,
                          owner=owner if status == "supported" else None, line=number,
                          restriction_sha256=digest(detail))
    require(rows and all(name in rows for name in (*aliases, *extras)), "incomplete S3 compatibility table")
    return list(rows.values())


def messaging_rows(service: str, text: str, model: dict) -> dict:
    actions = {}
    attributes = {}
    group = None
    target = None
    for number, line in enumerate(text.splitlines(), 1):
        line = line.strip()
        if line.startswith("## "):
            group = line[3:]
            require(group in model["operations"] and group not in actions,
                    f"unmatched or repeated {service} action: {group}")
            actions[group] = dict(name=group, owner=55 if service == "sqs" else 56,
                                  permissions=[], request={}, response={}, line=number)
            target = None
        elif line.startswith("### "):
            part = line[4:]
            if part.startswith(service.upper() + " API support - "):
                key = part.split(" - ", 1)[1]
                require(key not in attributes, "duplicate attribute table")
                target = attributes[key] = {}
            else:
                require(part in (f"{group} Request", f"{group} Response"), "wrong action association")
                target = actions[group][part.split()[-1].lower()]
        elif " requires the " in line:
            require(group and line.startswith(group + " requires the ") and
                    not actions[group]["permissions"], "incorrect permission association")
            values = re.findall(r"\b(?:CanManage|CanPublish|CanReceive|None)\b", line)
            require(values and not re.search(r"\bCan(?!Manage\b|Publish\b|Receive\b)\w+", line),
                    "unreviewed permission")
            actions[group]["permissions"] = values
        cells = table(line)
        if not cells or cells[1:] == ["Support", "Comments"]:
            continue
        name, flag, detail = cells
        require(target is not None and name and name not in target, "duplicate or unbound parameter")
        require(flag in {"**Y**", "**N**", "**P**"} and (flag != "**P**" or detail),
                "unreviewed support flag or missing partial restriction")
        target[name] = dict(support=flag[2], line=number, restriction_sha256=digest(detail))
    require(actions and attributes and all(a["request"] and a["permissions"] for a in actions.values()),
            "incomplete messaging action, parameters or permissions")
    return {"actions": list(actions.values()), "attributes": attributes}


def cockpit_rows(text: str) -> list[dict]:
    kinds = {"Mimir": "metrics", "Loki": "logs", "Tempo": "traces", "Prometheus": "alertmanager"}
    rows = {}
    kind = None
    methods = []
    authority = None
    for number, line in enumerate(text.splitlines(), 1):
        line = line.strip()
        if line.startswith("## "):
            kind = kinds.get(line.split()[1])
            require(kind, "unreviewed Cockpit API")
            methods, authority = [], None
        elif line.startswith("The base URL pattern"):
            authority = line.split("`")[1]
            scope = "alert-manager-id" if kind == "alertmanager" else "data-source-id"
            require(authority == f"https://<{scope}>.{kind}.cockpit.<region>.scw.cloud", "wrong Cockpit host")
        elif line.startswith(("Method:", "Methods:")):
            methods = line.split("`")[1::2]
            require(methods and set(methods) <= {"POST", "GET", "DELETE"}, "unknown Cockpit method")
        elif "Path:" in line:
            match = re.fullmatch(r"- Path: `(/[^`]+)`", line)
            require(match and methods and authority, "malformed Cockpit endpoint")
            path = validate_operation_path(match[1])
            for method in methods:
                key = (kind, method, path)
                require(key not in rows, "duplicate Cockpit endpoint")
                ingest = path.endswith(("/push", "/Export")) or path.startswith("/otlp/") or path in ("/jaeger", "/zipkin")
                rows[key] = dict(kind=kind, method=method, path=path, line=number, authority=authority,
                                 owner=66 if ingest else 65)
    require({k[0] for k in rows} == set(kinds.values()), "incomplete Cockpit source")
    return list(rows.values())


def registry_rows(text: str) -> list[dict]:
    # Only the push/pull subset follows from Scaleway's Docker instructions.
    admitted = {"1", "2", "3", "4a", "5", "6", "7"}
    rows = {}
    for line in text.splitlines():
        if not line.startswith("| end-"):
            continue
        fields = line.split("|")
        require(len(fields) == 7, "malformed distribution table")
        key = fields[1].strip().removeprefix("end-")
        require(key not in rows, "duplicate distribution row")
        rows[key] = dict(standard=key, methods=fields[2].split("`")[1::2],
                         uri=fields[3].strip(" `"), owner=29 if key in admitted else None,
                         status="push-pull" if key in admitted else "upstream-only")
    require(admitted <= rows.keys(), "missing distribution operation")
    return list(rows.values())
