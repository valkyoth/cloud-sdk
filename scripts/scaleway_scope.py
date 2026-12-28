"""Apply the maintainer's 2026-12-28 scope decision to immutable discovery evidence."""

from copy import deepcopy
from collections import Counter

from provider_drift_model import canonical_sha256
from scaleway_clients import read_routes, require

# Discovery always retains the original visibility and unresolved discrepancies.
# A subsequent refresh must re-review eligibility, not inherit by product name.
CONTROL = "f40d93cc003fa63ab92d45a9614e6a3ab034c58b45c56b0b3d064f1e6e77332f"
VPC = ("GET", "/vpc/v2/regions/{}/routes-with-nexthop")
PANEL = ("GET", "/webhosting/v1/regions/{}/control-panels")
REVIEWED_READS = {VPC: "ListRoutesWithNexthop", PANEL: "ListControlPanels"}
MOVE = ("POST", "/lb/v1/zones/{}/lbs/{}/move-regional-ipam-ip")
OLDER_MOVE = ("POST", "/lb/v1/zones/{}/lbs/{}/move-ipam")
SDK_VERSIONS = {("artifactregistry", "v1alpha1"): 28, ("billing", "v2"): 17,
                ("dataviz", "v1alpha1"): 64, ("resource", "v1"): 67, ("vps", "v1"): 39}


def compare_clients(control: dict, report: dict, clients: dict) -> None:
    from scaleway_sdk_surface import key
    go = {key(op): op for file in report["files"].values() for op in file["routes"]}
    require(len(go) == 1657 and report["control_sha256"] == CONTROL
            and canonical_sha256(control) == CONTROL, "review the new SDK/control source set")
    # Path parameter spellings are normalized; method, version, locality and
    # every literal segment are retained. The JS-only spelling is not an alias.
    require(go.keys() - clients["python"] == {VPC} and not clients["python"] - go.keys(),
            "Python/Go API coverage changed")
    require(go.keys() - clients["js"] == {VPC, MOVE} and clients["js"] - go.keys() == {OLDER_MOVE},
            "JavaScript/Go API coverage changed")
    require(go[MOVE]["scope"] == "catalog-supported", "load balancer migration source changed")
    require({k: o["operation_id"] for k, o in go.items()
             if o["scope"] == "catalog-unresolved"} == REVIEWED_READS, "unlisted SDK scope changed")
    require({(o["family"], o["version"]) for o in control["sdk_only_candidates"]} == SDK_VERSIONS.keys(),
            "review supplemental SDK families")


def classify(control: dict, report: dict, clients: dict) -> dict:
    from scaleway_sdk_surface import key
    compare_clients(control, report, clients)
    result = deepcopy(control)
    counts = Counter()
    for entry in result["entries"]:
        if entry["disposition"] != "unresolved":
            continue
        rows = entry["operations"]
        require(entry["visibility"] == "unlisted", "unexpected unlisted classification")
        if len(rows) == 1 and key(rows[0]) in REVIEWED_READS:
            entry.update(disposition="supported", experimental=True,
                         reason="Schema corroborated by public Go client and customer CLI")
        else:
            require(not any(key(op) in REVIEWED_READS for op in rows), "mixed unlisted interface")
            entry.update(disposition="unlisted-only",
                         reason="Track for drift; no corresponding customer SDK operation")
        counts[entry["disposition"]] += len(rows)
    require(counts == {"supported": 2, "unlisted-only": 74}, "unlisted operations changed")
    for item in result["sdk_only_candidates"]:
        family = item["family"]
        item["checkpoint"] = SDK_VERSIONS[family, item["version"]]
        if family == "resource":
            item.update(disposition="model", reason="ResourceType for Audit Trail; no HTTP client")
        else:
            item.update(disposition="sdk-supplement", reason="Experimental; review by SDK route, not family")
    return result


def reviewed(control: dict) -> tuple[dict, list[tuple[dict, dict]]]:
    from scaleway_sdk_surface import DIRECTORY, SDK, replay
    from scaleway_sdk_experimental import experimental_schemas
    require(canonical_sha256(control) == CONTROL, "inventory changed; new scope review required")
    artifact, model, report = replay(control, DIRECTORY, SDK)
    supplements = [(artifact | {"experimental": True}, model)]
    supplements.extend(experimental_schemas(control, DIRECTORY, SDK))
    return classify(control, report, read_routes()), supplements
