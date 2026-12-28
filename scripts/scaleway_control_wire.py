"""Reviewed Scaleway control query, choice and file-transfer semantics for generators."""

from __future__ import annotations

from collections import defaultdict
import re

from scaleway_compatibility import require
from scaleway_ownership import operation_key
from scaleway_pagination import deref


# These are scalar strings in the spec. The clients join list inputs before encoding.
CSV = {
    "instance/v1/Api/ListIps": ("tags",),
    "instance/v1/Api/ListPlacementGroups": ("tags",),
    "instance/v1/Api/ListSecurityGroups": ("tags",),
    "instance/v1/Api/ListServers": ("private_networks", "servers", "tags"),
    "instance/v1/Api/ListPrivateNICs": ("tags",),
    "instance/v1/Api/ListVolumes": ("tags",),
    "dedibox/v1/Api/ListOffers": ("sold_in",),
}
# SDK-only filters are evidence, not implicit additions to a documented operation.
EXTRA_QUERY = {
    "lb/v1/ZonedApi/ListIPs": ("attached",),
    "lb/v1/ZonedApi/DeleteLb": ("migrate_flexip_to_ipam",),
}
REQUIRED_QUERY = {
    "autoscaling/v1alpha2/Api/ListAlerts": {"group_id", "project_id"},
    "file/v1alpha1/Api/ListSnapshots": {"project_id", "organization_id"},
    "functions/v1beta1/Api/ListTriggers": {"function_id", "namespace_id", "project_id"},
    "containers/v1beta1/Api/ListTriggers": {"container_id", "namespace_id", "project_id"},
    "generative_apis/v1/Api/ListConsumptionLimits": {"organization_id", "project_id"},
    "transactional_email/v1alpha1/Api/ListOfferSubscriptions": {"organization_id", "project_id"},
    "mailbox/v1alpha1/Api/ListForwardings": {"project_id", "organization_id"},
}
CHOICE = re.compile(r"(Precisely one|One) of ([a-z0-9_, ]+) (can be set|is required)\.")


def _choices(fields: dict) -> tuple[list, list]:
    """Cross-check each marker against the full, case-sensitive set of sibling fields."""
    groups = defaultdict(list)
    for name, field in fields.items():
        if "x-one-of" in field:
            group = field["x-one-of"]
            require(isinstance(group, str) and group, "unrecognized choice group")
            groups[group].append(name)
    exclusive, mandatory = [], []
    for names in groups.values():
        modes = set()
        for name in names:
            matches = CHOICE.findall(fields[name].get("description", ""))
            require(len(matches) == 1, f"unreviewed choice wording: {name}")
            prefix, members, mode = matches[0]
            require(sorted(members.split(", ")) == sorted(names) and
                    (prefix, mode) in {("Precisely one", "can be set"), ("One", "is required")},
                    f"mismatched choice group: {name}")
            modes.add(mode)
        require(len(modes) == 1, "contradictory choice modes")
        (mandatory if "is required" in modes else exclusive).append(names)
    return exclusive, mandatory


def body_groups(node: dict) -> dict:
    """Return mutually exclusive and exactly-one groups, including single required arms."""
    props = node.get("properties", {})
    exclusive, required = _choices(props)
    groups = []
    clauses = list(node.get("allOf", []))
    if "oneOf" in node:
        clauses.append({"oneOf": node["oneOf"]})
    for clause in clauses:
        require(set(clause) == {"oneOf"} and clause["oneOf"], "unrecognized choice clause")
        group = []
        for arm in clause["oneOf"]:
            require(set(arm) == {"required"} and len(arm["required"]) == 1, "unsupported body alternative")
            name = arm["required"][0]
            require(name in props and name not in group, "unknown or duplicate body alternative")
            group.append(name)
        groups.append(group)
    if required or exclusive:
        require(sorted(map(sorted, groups)) == sorted(map(sorted, required)), "disagreeing body choices")
    return {"exclusive": exclusive, "mandatory": groups}


def query_plan(entry: dict, schema: dict, row: dict) -> dict:
    """Return list encoding and choice metadata; omitted keys remain scalar, single-use."""
    key = operation_key(entry, row)
    item = schema["paths"][row["path"]]
    op = item[row["method"].lower()]
    fields, repeated = {}, []
    csv = CSV.get(key, ())
    for raw in [*item.get("parameters", []), *op.get("parameters", [])]:
        p = deref(schema, raw)
        if p["in"] != "query":
            continue
        name = p["name"]
        require(name not in fields and "x-one-of" not in p, f"ambiguous query: {key}")
        value = deref(schema, p["schema"])
        fields[name] = value | {"description": p.get("description", "")}
        if value["type"] == "array":
            require(p.get("style", "form") == "form" and p.get("explode", True) is True and
                    deref(schema, value["items"])["type"] == "string",
                    f"unreviewed repeated query: {key}.{name}")
            repeated.append(name)
        elif name in csv:
            require(value["type"] == "string", f"changed CSV query: {key}.{name}")
        else:
            require(value["type"] in ("string", "boolean", "integer", ["string", "null"],
                                      ["boolean", "null"], ["integer", "null"]), "unreviewed query type")
    require(set(csv) <= fields.keys() and set(csv).isdisjoint(repeated), "missing CSV filter")
    extra = EXTRA_QUERY.get(key, ())
    require(set(extra).isdisjoint(fields), "SDK-only query is now documented")
    exclusive, mandatory = _choices(fields)
    required = REQUIRED_QUERY.get(key)
    require((not mandatory and required is None) or
            (len(mandatory) == 1 and set(mandatory[0]) == required), f"changed query choice: {key}")
    return dict(repeated=repeated, csv=list(csv), exclusive=exclusive, mandatory=mandatory,
                excluded_sdk=list(extra))


def file_modes(entry: dict, schema: dict, row: dict) -> dict:
    """Identify file-shaped payloads without enabling an alternate download protocol."""
    key = operation_key(entry, row)
    op = schema["paths"][row["path"]][row["method"].lower()]
    modes = {}
    raw_get = key == "instance/v1/Api/GetServerUserData"
    raw_set = key == "instance/v1/Api/SetServerUserData"
    if raw_get or raw_set:
        require(row["path"] == "/instance/v1/zones/{zone}/servers/{server_id}/user_data/{key}"
                and row["method"] == ("GET" if raw_get else "PATCH"), "changed user-data wire")
    for status, response in op["responses"].items():
        for media, part in deref(schema, response).get("content", {}).items():
            ref = part["schema"].get("$ref")
            if ref in {"#/components/schemas/scaleway.std.File", "#/components/schemas/scw.File"}:
                require(media == "application/json" and status.startswith("2"), "unexpected File envelope")
                modes[status] = "raw" if raw_get else "json-file"
    body = deref(schema, op.get("requestBody", {})).get("content", {})
    if raw_get:
        require(modes == {"200": "raw"} and not body, "changed Instance raw response")
    if raw_set:
        require(body == {"*/*": {"schema": {"type": "string", "format": "binary"}}}
                and set(op["responses"]) == {"204"}, "changed Instance raw request")
        modes["request"] = "raw-text/plain"
    else:
        require(set(body) <= {"application/json"}, "unreviewed raw request")
    return modes
