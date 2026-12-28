"""Decide each required nullable control input from pinned, operation-specific evidence."""
from __future__ import annotations

from dataclasses import dataclass

from scaleway_compatibility import require
from scaleway_field_graph import fingerprint, operation_graph, pointer
from scaleway_ownership import operation_key
from scaleway_projection_fields import Fields
import scaleway_sdk_surface as go
from scaleway_sdk_wire import structure
from scaleway_supplement_sdk import Types

ROOT = "request/body/properties/"
INLINE = "request/body/content/" + pointer("application/json") + "/schema"
METAL = "baremetal/v1/Api/BatchCreateServers"
VPC = "vpc/v2/Api/SetAcl"
DNS = "domain/v2beta1/Api/UpdateDNSZone"
REPORT = "environmental_footprint/v1alpha1/UserApi/DownloadImpactReport"
PROCESS = "qaas/v1alpha1/Api/CreateProcess"
ZONES = ("fr-par-1", "fr-par-2", "nl-ams-1", "nl-ams-2", "pl-waw-2", "pl-waw-3")
# Hash the operation graph itself, not just the description or a ledger label.
# This includes the containing required array, enum and operation description.
GRAPHS = {
    METAL: "106ce960472266fc198bf9a4c2a3c6c02644ecc10f32b41cfb2f7dbb236843ad",
    VPC: "d948c8a82b50fb3eb45977134f30107b9ce07cfeae9a3f23b2f81ca4337ed4a7",
    DNS: "fd4e0f5b782004047d345bba67b1c08443ddddf8197d1ab3bd8d4bf81ca76493",
    REPORT: "ceae77ee54f3ae53a02632f3a49fe531476b9989cd74d061933cca2ca8343ae7",
    PROCESS: "a5b9e4a875d69b19bbe4a6f1332d0ab69635a62ec5e6034e5cd21dec129154fa",
}
PROJECTS = "https://www.scaleway.com/en/docs/organizations-and-projects/project/add-resources-project/"
FOOTPRINT = "https://www.scaleway.com/en/developers/api/environmental-footprint"


@dataclass(frozen=True)
class Decision:
    model: str
    symbol: str
    policy: str
    rationale: str
    go_name: str
    go_type: str
    reference: str = INLINE
    documentation: str = ""


DECISIONS = {
    (VPC, ROOT + "rules/items/properties/description"): Decision(
        "AclRuleInput", "DESCRIPTION", "explicit_null",
        "Use AclRuleInput::without_description to encode the required member as null.",
        "Description", "*string", "#/components/schemas/scaleway.vpc.v2.AclRule"),
    (METAL, ROOT + "common_configuration/properties/zone"): Decision(
        "CreateServerRequest", "ZONE", "enum_excludes_null",
        "The six-value enum excludes null. The zone must equal the approved batch route.",
        "Zone", "scw.Zone", "#/components/schemas/scaleway.baremetal.v1.CreateServerRequest"),
    (REPORT, ROOT + "date"): Decision(
        "DownloadImpactReport", "DATE", "concrete_date",
        "A required report date selects the reviewed period. Null selects no period.",
        "Date", "*time.Time", documentation=FOOTPRINT),
    (PROCESS, ROOT + "platform_id"): Decision(
        "CreateProcess", "PLATFORM_ID", "concrete_identity",
        "The specified platform is independently bound to this process.",
        "PlatformID", "*string"),
    (PROCESS, ROOT + "application_id"): Decision(
        "CreateProcess", "APPLICATION_ID", "concrete_identity",
        "The specified application is independently bound to this process.",
        "ApplicationID", "*string"),
    (DNS, ROOT + "new_dns_zone"): Decision(
        "UpdateDNSZone", "NEW_DNS_ZONE", "concrete_target",
        "Only an explicit rename within the reviewed project; no project-transfer inference.",
        "NewDNSZone", "*string", documentation=PROJECTS),
}


def go_evidence(key: str, decision: Decision, entry: dict, source: dict, row: dict, name: str) -> dict:
    """Parse the pinned Go request structure. Omitting a key never proves a JSON null."""
    require(go.REVISION == "12bf62aead45535f1a6f537530fa84e81b78a2e5",
            f"{key}: refresh reviewed Go null evidence")
    package = Types(entry, source).package
    request = package.request(row)
    model = request
    if key == METAL:
        require(package.field(request, "common_configuration").kind == "*CreateServerRequest",
                f"{key}: changed Go configuration")
        model = "CreateServerRequest"
    if key == VPC:
        require(package.field(request, "rules").kind == "[]*ACLRule", f"{key}: changed Go rules")
        model = "ACLRule"
    declared, body = package.structs[model.lower()]
    member = structure(body).fields[decision.go_name]
    tag = "-" if key == METAL else name
    omit = key in {REPORT, PROCESS, DNS}
    require(model == declared and (member.kind, member.tag, member.omit) == (decision.go_type, tag, omit),
            f"{key}: stale Go wire evidence for {name}")
    return dict(source=go.RAW + package.path, request=request, member=model + "." + member.name,
                kind=member.kind, tag=member.tag, omitempty=member.omit)


def review(fields: Fields, entry: dict, source: dict, row: dict) -> dict:
    """Run after the graph join so both the source and local addresses can be pinned."""
    key = fields.key
    candidates = {pos for pos, fact in fields.rows.items() if pos.startswith("request/")
                  and fact.get("location") == "Body" and fact.get("presence") == "schema"
                  and fact.get("nullable")}
    pinned = {pos for op, pos in DECISIONS if op == key}
    require(candidates == pinned, f"{key}: required nullable inputs: "
            f"unexpected {sorted(candidates - pinned)}, stale {sorted(pinned - candidates)}")
    if not candidates:
        return {}
    graph = operation_graph(source, row["path"], row["method"])
    require(operation_key(entry, row) == key and fingerprint(graph) == GRAPHS[key],
            f"{key}: stale required nullable source evidence")
    result = {}
    for pos in sorted(candidates):
        decision = DECISIONS[key, pos]
        fact = fields.rows[pos]
        name = pos.split("/")[-1]
        address = decision.reference + "/properties/" + name
        kind = "Timestamp" if key == REPORT else "String"
        require(fact["source_address"] == address and name in graph[decision.reference]["required"]
                and graph[address]["type"] == ["string", "null"]
                and (fact["model"], fact["symbol"]) == (decision.model, decision.symbol)
                and fact["rust_type"] == "sdk::Text" and fact["kind"] == kind
                and fact["choices"] == (ZONES if key == METAL else ()),
                f"{key}: stale required nullable representation {pos}")
        evidence = go_evidence(key, decision, entry, source, row, name)
        policy = decision.policy
        details = dict(model=decision.model, symbol=decision.symbol, policy=policy,
                       reason=decision.rationale, source=entry["schema_url"], source_address=address,
                       graph_sha256=GRAPHS[key], go=evidence,
                       documentation=decision.documentation or entry["schema_url"])
        fields.counts["required_nullable." + policy] += 1
        if key == VPC:
            details["null_constructor"] = "AclRuleInput::without_description"
        elif key == METAL:
            details["enum"] = ZONES
        else:
            fields.limits[pos] = fact["restriction"] = policy
            fields.counts["restriction." + policy] += 1
        fact["null_decision"] = result[pos] = details
    return result
