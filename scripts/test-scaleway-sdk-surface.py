#!/usr/bin/env python3
"""Offline regressions for Scaleway generated SDK coverage and C3 wire declarations."""

import argparse
from collections import Counter
from contextlib import redirect_stdout
from copy import deepcopy
import gzip
import hashlib
import io
from pathlib import Path
import shutil
import sys
import tempfile
import unittest
from unittest.mock import patch

import check_scaleway_coverage as coverage
from scaleway_field_graph import fingerprint, operation_graph
import scaleway_sdk_surface as s
from scaleway_source_fetch import InventoryError


CONTROL = s.DIRECTORY
BASE = "/artifact-registry/v1alpha1/regions/{region}/"
SCHEMA = "artifact-registry.openapi.json"


def locked(path):
    return s.load_json(s.read(path))


def setUpModule():
    global control, files, historical, entry, schema, report
    blocker = patch("check_scaleway_inventory.fetch", side_effect=AssertionError("unexpected network"))
    blocker.start()
    unittest.addModuleCleanup(blocker.stop)
    control = locked(CONTROL / "inventory.json")
    files, historical = s.sources(control, CONTROL, s.SDK)
    entry, schema = s.artifact_registry(control, CONTROL, s.SDK)
    report = locked(s.SDK / "routes.json")


class Locks(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.sdk = self.root / "sdk"
        shutil.copytree(s.SDK, self.sdk)

    def verify(self):
        return s.replay(control, CONTROL, self.sdk)

    def test_capture_is_exact_and_replayable(self):
        locked_sources = locked(self.sdk / "sources.json")["sources"]
        replay = s.Sources(self.sdk)

        def archived(url, budget, *, timeout):
            self.assertTrue(0 < timeout <= 60 and 0 < budget <= s.MAX_SOURCE)
            expected = locked_sources[len(replay.records)]
            self.assertEqual(url, expected["url"])
            return replay.get(url, expected)

        target = self.root / "capture"
        with patch("check_scaleway_inventory.fetch", side_effect=archived), redirect_stdout(io.StringIO()):
            s.replay(control, CONTROL, target, history=self.sdk)
        self.assertEqual(replay.records, locked_sources)
        self.assertEqual(s.replay(control, CONTROL, target), (entry, schema, report))

    def test_capture_fails_closed_on_public_retrieval_error(self):
        target = self.root / "rejected"
        with patch("check_scaleway_inventory.fetch", side_effect=InventoryError("source unavailable")) as fetch:
            with self.assertRaisesRegex(InventoryError, "source unavailable"):
                s.replay(control, CONTROL, target, history=self.sdk)
        self.assertEqual(fetch.call_count, 1)
        self.assertEqual(fetch.call_args.args[0], s.REPO + "/releases")
        for name in ("sources.json", "routes.json", SCHEMA):
            self.assertFalse((target / name).exists())

    def test_deterministic_regeneration_without_outputs(self):
        target = self.root / "candidate"
        for name in ("routes.json", SCHEMA):
            (self.sdk / name).unlink()
        s.replay(control, CONTROL, self.sdk, output=target)
        self.assertEqual({p.name for p in target.iterdir()}, {"routes.json", SCHEMA})
        for path in target.iterdir():
            self.assertEqual(path.read_bytes(), (s.SDK / path.name).read_bytes())
        with self.assertRaises(FileExistsError):
            s.replay(control, CONTROL, self.sdk, output=target)
        with self.assertRaises(FileExistsError):
            s.replay(control, CONTROL, self.sdk, history=s.SDK)

    def test_changed_projection(self):
        for name in ("routes.json", SCHEMA):
            path = self.sdk / name
            path.write_bytes(b"{}\n")
            with self.assertRaisesRegex(InventoryError, "projection differs"):
                self.verify()
            shutil.copyfile(s.SDK / name, path)

    def test_linked_source_or_lock(self):
        for name in ["sources/" + s.RESELLER["sha256"] + ".gz", "sources.json", SCHEMA]:
            path = self.sdk / name
            path.unlink()
            path.symlink_to(s.SDK / name)
            with self.assertRaises(ValueError):
                self.verify()
            path.unlink()
            shutil.copyfile(s.SDK / name, path)

    def test_malformed_incomplete_or_reordered_records(self):
        path = self.sdk / "sources.json"
        records = locked(path)["sources"]
        for values in (records[:-1], [None] + records[1:], records[::-1], [records[0]] * len(records)):
            path.write_bytes(s.canonical_bytes({"sources": values}))
            with self.assertRaises(InventoryError):
                self.verify()
        path.write_bytes(b'{"sources":[],"sources":[]}')
        with self.assertRaisesRegex(InventoryError, "duplicate"):
            self.verify()

    def test_archive_not_in_manifest(self):
        (self.sdk / "sources" / "extra.gz").touch()
        with self.assertRaisesRegex(InventoryError, "untracked"):
            self.verify()

    def test_rehashed_go_blob_still_must_match_git_tree(self):
        path = self.sdk / "sources.json"
        manifest = locked(path)
        artifact = next(v for v in manifest["sources"] if v["url"] == s.RAW + s.ART)
        raw = files[s.ART].replace("unknown_status", "unknown_metric").encode()
        digest = hashlib.sha256(raw).hexdigest()
        artifact.update(sha256=digest, size_bytes=len(raw))
        (self.sdk / "sources" / (digest + ".gz")).write_bytes(gzip.compress(raw))
        path.write_bytes(s.canonical_bytes(manifest) + b"\n")
        with self.assertRaisesRegex(InventoryError, "SDK blob mismatch"):
            self.verify()

    def test_corrupt_archives_and_expansion_limit(self):
        path = self.sdk / "sources" / (s.RESELLER["sha256"] + ".gz")
        path.write_bytes(gzip.compress(b"z" * (s.MAX_SOURCE + 1)))
        with self.assertRaisesRegex(InventoryError, "byte limit"):
            self.verify()
        path.write_bytes(b"not gzip")
        with self.assertRaises(gzip.BadGzipFile):
            self.verify()

    def test_changed_control_snapshot(self):
        with self.assertRaisesRegex(InventoryError, "C1 tree mismatch"):
            s.replay(control | {"sdk_revision": "a" * 40}, CONTROL, self.sdk)
        with self.assertRaisesRegex(InventoryError, "projection differs"):
            s.replay(control | {"documentation_build": "changed"}, CONTROL, self.sdk)

    def test_rejected_tree_shapes(self):
        tree = s.load_json(s.Sources(CONTROL).get(s.TREE["url"], s.TREE))
        blob = next(r for r in tree["tree"] if r["path"] == s.ART)
        for override in ({"mode": "120000"}, {"type": "tree"}, {"size": True},
                         {"sha": "abc"}, {"path": "api/../other_sdk.go"}):
            with self.subTest(override=override), self.assertRaises(InventoryError):
                s.generated(tree | {"tree": [blob | override if r == blob else r for r in tree["tree"]]})
        for override in ({"truncated": True}, {"sha": "0" * 40},
                         {"tree": tree["tree"] + [blob]}, {"tree": [blob]}):
            with self.assertRaises(InventoryError):
                s.generated(tree | override)

    def test_release_evidence_required(self):
        record = locked(s.SDK / "sources.json")["sources"][0]
        releases = s.load_json(s.Sources(s.SDK).get(s.REPO + "/releases", record))
        tag = next(t for t in releases if t["tag_name"] == "v1.44.0")
        for alternatives in ([], [tag, tag], [tag | {"draft": True}], [tag | {"body": "Artifact Registry"}]):
            with self.assertRaises(InventoryError):
                s.check_release(s.canonical_bytes(alternatives))


class Routes(unittest.TestCase):
    def test_exhaustive_disjoint_report(self):
        rows = [r for f in report["files"].values() for r in f["routes"]]
        self.assertEqual(len(files), 65)
        self.assertEqual(set(files), set(report["files"]))
        self.assertEqual(len({s.key(r) for r in rows}), 1657)
        self.assertEqual(Counter(r["scope"] for r in rows), {
            "catalog-supported": 1439, "catalog-private": 8, "catalog-unresolved": 2,
            "public-experimental": 18, "unresolved": 137, "deprecated-regional": 53,
        })
        matches = [r for r in rows if "catalog" in r]
        self.assertEqual(len(matches), 1449)
        self.assertTrue(all(s.key(r) == s.key(r["catalog"]) for r in matches))
        self.assertEqual(Counter(r["disposition"] for r in report["catalog_only"]),
                         {"supported": 21, "unresolved": 74})
        self.assertEqual({s.key(r) for r in matches + report["catalog_only"]},
                         {s.key(r) for e in control["entries"] for r in e["operations"]})
        self.assertEqual(report["sdk_only_candidates"], control["sdk_only_candidates"])
        for path, group in report["files"].items():
            lines = files[path].splitlines()
            for row in group["routes"]:
                self.assertIn("Path:", lines[row["line"] - 1])

    def test_scope_and_nonpromotion(self):
        sdk = report["files"]
        model = sdk["api/resource/v1/resource_sdk.go"]
        self.assertFalse(model["routes"])
        self.assertIn("ResourceType", model["model"])
        lb = sdk["api/lb/v1/lb_sdk.go"]["routes"]
        self.assertEqual([r["operation_id"] for r in lb if r["scope"] == "unresolved"], ["TransferToIpam"])
        self.assertTrue(all((r["scope"] == "deprecated-regional") == ("/regions/" in r["path"]) for r in lb))
        for family, version, count in (("dataviz", "v1alpha1", 19), ("billing", "v2", 16), ("vps", "v1", 12)):
            rows = sdk[f"api/{family}/{version}/{family}_sdk.go"]["routes"]
            self.assertEqual(Counter(r["scope"] for r in rows), {"unresolved": count})
        retired = report["superseded_reseller"]
        self.assertEqual(sum("successor" in r for r in retired), 7)
        self.assertEqual([r["operation_id"] for r in retired if "review" in r], ["ListConsumptions"])
        self.assertTrue(all(r["scope"] == "superseded" for r in retired))

    def test_new_catalog_route_requires_review(self):
        for extra in (control["entries"][0], entry, entry | {"family": "renamed"}):
            with self.assertRaises(InventoryError):
                s.compare(control | {"entries": control["entries"] + [extra]}, files, historical)

    def test_stale_classification_rejected(self):
        for file, evidence in (("lb/v1/lb", "Deprecated: NewAPI"),
                               ("resource/v1/resource", "ResourceType string"),
                               ("audit_trail/v1alpha1/audit_trail", "resource_v1.ResourceType")):
            path = f"api/{file}_sdk.go"
            with self.assertRaises(InventoryError):
                s.compare(control, files | {path: files[path].replace(evidence, "")}, historical)
        with self.assertRaises(InventoryError):
            s.compare(control, files, historical | {"info": {"description": ""}})

    def test_unsupported_method_body_or_path(self):
        for term in ('"https://other.invalid"', '"/../x"', '"/%2F"', '"/{foo}"', '"/" + req.Name',
                     '"/" + fmt.Sprint(other.Value)', '"/" + fmt.Sprint(req.X) + "?v="'):
            with self.assertRaises(InventoryError):
                s.template(term)
        for before, after in (('Method: "GET"', 'Method: "NEW"'), ("Path:   ", "Path: "),
                              ("s.client.Do(scwReq,", "other.Do(scwReq,"), ("func (s *API)", "func (z *API)")):
            with self.assertRaises(InventoryError):
                s.requests(files[s.ART].replace(before, after))


def operation(name):
    row = next(o for o in entry["operations"] if o["operation_id"] == name)
    return schema["paths"][row["path"]][row["method"].lower()]


def query(name):
    return {p["name"]: p for p in operation(name)["parameters"] if p["in"] == "query"}


class ArtifactRegistry(unittest.TestCase):
    def test_exact_routes_and_c3_projection(self):
        self.assertEqual(s.parse_schema(s.read(s.SDK / SCHEMA)), schema)
        expected = {}
        for plural, single, parameter in (("registries", "Registry", "registry_id"),
                                          ("namespaces", "Namespace", "namespace_id"),
                                          ("repositories", "Repository", "repository_id"),
                                          ("artifacts", "Artifact", "artifact_id")):
            collection = BASE + plural
            detail = collection + "/{" + parameter + "}"
            expected["List" + plural.title()] = "GET", collection
            expected["Get" + single] = "GET", detail
            if single != "Artifact":
                expected["Delete" + single] = "DELETE", detail
            if single in ("Registry", "Namespace"):
                expected["Create" + single] = "POST", collection
                expected["Update" + single] = "PATCH", detail
        tags = BASE + "artifacts/{artifact_id}/tags"
        expected.update(DeleteArtifacts=("DELETE", BASE + "artifacts"),
                        CreateArtifactTag=("POST", tags), DeleteArtifactTags=("DELETE", tags))
        self.assertEqual(expected, {r["operation_id"]: (r["method"], r["path"]) for r in entry["operations"]})
        with patch.object(coverage, "schemas", return_value=[(entry, schema)]):
            with self.assertRaisesRegex(InventoryError, "stale risk review"):
                coverage.summarize(coverage.control_contracts(control))
        # The approved scope adds this flag to the raw SDK projection. Losing
        # the flag must never silently turn it into a listed public contract.
        with patch.object(coverage, "schemas", return_value=[(entry | {"experimental": True}, schema)]):
            ledger = coverage.summarize(coverage.control_contracts(control))
        self.assertEqual(len(ledger), 18)
        self.assertEqual(sum(r["fields"] for r in ledger.values()), 428)
        for key, row in ledger.items():
            self.assertTrue(key.startswith("artifactregistry/v1alpha1/Api/"))
            self.assertEqual(row["stability"], "experimental")
            self.assertEqual((row["owner"], row["locality"], row["responses"]), (28, "region", ["2XX"]))
            self.assertEqual((row["authority"], row["auth"]), ("api.scaleway.com", "X-Auth-Token"))
            self.assertEqual(row["source"], s.RAW + s.ART)
            op = operation(key.split("/")[-1])
            region = op["parameters"][0]
            self.assertEqual((region["name"], region["in"], region["schema"]["enum"]), ("region", "path", ["it-mil"]))
            for p in op["parameters"]:
                if p["in"] == "path":
                    self.assertTrue(p["required"])
                    self.assertEqual(p["schema"]["minLength"], 1)

    def test_list_filters_and_exactly_one_scope(self):
        selectors = {"Registries": ["name", "project_id", "organization_id"],
                     "Namespaces": ["name", "registry_id"], "Repositories": ["namespace_id", "name"],
                     "Artifacts": ["repository_id", "tags_filter"]}
        for resource, fields in selectors.items():
            params = query("List" + resource)
            self.assertEqual(list(params), ["page", "page_size", "order_by", *fields])
            mandatory = [] if resource == "Registries" else [k for k in fields if k.endswith("_id")]
            self.assertEqual([k for k, p in params.items() if p["required"]], mandatory)
            self.assertEqual(params["page"]["schema"]["format"], "int32")
            self.assertEqual(params["page_size"]["schema"]["format"], "uint32")
            self.assertEqual(params["page_size"]["schema"]["maximum"], 2**32 - 1)
            order = params["order_by"]["schema"]
            self.assertEqual(order["enum"], ["created_at_asc", "created_at_desc", "name_asc", "name_desc"])
            self.assertEqual(order["default"], "created_at_asc")
        self.assertEqual(operation("ListRegistries")["x-exactly-one-query"], ["project_id", "organization_id"])
        self.assertEqual(operation("ListRegistries")["x-go-config-defaults"],
                         ["Region", "PageSize", "ProjectID", "OrganizationID"])
        tags = query("ListArtifacts")["tags_filter"]["schema"]
        self.assertEqual(tags["enum"], ["all", "tagged_only", "untagged_only"])
        self.assertEqual(tags["default"], "all")

    def test_json_request_omission_and_two_repeated_delete_queries(self):
        bodies = {"CreateArtifactTag": (["name"], []),
                  "CreateRegistry": (["name", "project_id"], ["description", "default_kms_key_id"]),
                  "CreateNamespace": (["name", "registry_id"], ["description", "kms_key_id"]),
                  "UpdateRegistry": ([], ["description", "default_kms_key_id"]),
                  "UpdateNamespace": ([], ["description", "kms_key_id"])}
        for r in entry["operations"]:
            name = r["operation_id"]
            op = operation(name)
            self.assertEqual("requestBody" in op, name in bodies)
            if name in bodies:
                required, optional = bodies[name]
                self.assertTrue(op["requestBody"]["required"])
                body = op["requestBody"]["content"]["application/json"]["schema"]
                self.assertEqual(body.get("required", []), required)
                self.assertEqual(set(body["properties"]), set(required + optional))
                for field, node in body["properties"].items():
                    self.assertEqual(node["type"], "string")
                    self.assertEqual(node["x-go-json"].endswith(",omitempty"), field in optional)
        for name, key in (("DeleteArtifacts", "artifact_ids"), ("DeleteArtifactTags", "names")):
            params = query(name)
            self.assertEqual(list(params), [key])
            p = params[key]
            self.assertEqual((p["style"], p["explode"], p["required"]), ("form", True, True))
            self.assertEqual(p["schema"]["items"], {"type": "string"})
            self.assertEqual(p["schema"]["minItems"], 1)


    def test_response_models_and_status_values(self):
        models = schema["components"]["schemas"]
        for r in entry["operations"]:
            name = r["operation_id"]
            response = operation(name)["responses"]["2XX"]
            if name == "DeleteArtifacts":
                self.assertNotIn("content", response)
                continue
            if name.startswith("List"):
                model = name + "Response"
                listing = models[model]["properties"]
                plural = name[4:].lower()
                self.assertEqual(set(listing), {plural, "total_count"})
                self.assertEqual(listing["total_count"]["format"], "uint64")
                item = {"registries": "Registry", "namespaces": "Namespace",
                        "repositories": "Repository", "artifacts": "Artifact"}[plural]
                self.assertEqual(listing[plural]["items"], s.ref(item))
            else:
                model = next(m for m in ("Artifact", "Registry", "Namespace", "Repository") if m in name)
            self.assertEqual(response["content"]["application/json"]["schema"], s.ref(model))
        common = {"id", "name", "region", "srn", "size", "status", "created_at"}
        extras = {"Artifact": {"digest", "repository_id", "tags"},
                  "Repository": {"namespace_id", "updated_at"},
                  "Registry": {"description", "updated_at", "hostname", "default_kms_key_id",
                               "project_id", "organization_id"},
                  "Namespace": {"description", "updated_at", "registry_id", "kms_key_id"}}
        for name, extra in extras.items():
            properties = models[name]["properties"]
            self.assertEqual(set(properties), common | extra)
            self.assertEqual(properties["size"]["maximum"], 2**64 - 1)
            self.assertEqual(properties["size"]["x-go-type"], "scw.Size")
            self.assertEqual(properties["created_at"]["format"], "date-time")
            self.assertEqual(properties["created_at"]["type"], ["string", "null"])
            values = ["unknown_status", "ready", "locked"]
            if name in {"Registry", "Namespace"}:
                values.insert(2, "deleting")
            if name == "Namespace":
                values.append("key_rotating")
            self.assertEqual(properties["status"]["enum"], values)
            self.assertEqual(properties["status"]["default"], "unknown_status")

    def test_c3_fingerprints_reach_nested_fields_and_selector(self):
        for name, change in (
            ("artifacts", lambda doc: doc["components"]["schemas"]["Artifact"]["properties"]["status"]["enum"].pop()),
            ("registries", lambda doc: doc["paths"][BASE + "registries"]["get"].pop("x-exactly-one-query")),
        ):
            candidate = deepcopy(schema)
            change(candidate)
            self.assertNotEqual(fingerprint(operation_graph(candidate, BASE + name, "GET")),
                                fingerprint(operation_graph(schema, BASE + name, "GET")))

    def test_reject_silent_projection_loss(self):
        for before, after in (
            ("scw.RegionItMil", "scw.RegionFrPar"), ("Precisely one of", "One of"),
            ("Size scw.Size", "Size float32"), ('"unknown_status",', '"other",'),
            ('json:"description,omitempty"', 'json:"region,unknown"'),
            ('"order_by", req.OrderBy', '"order_by", req.Name'),
            ("parameter.AddToQuery(query,", "parameter.Unknown(query,"),
            ("scwReq.SetBody(req)", "scwReq.SetBody(nil)"),
            ("var resp Registry", "var resp Unknown"), ("s.client.Do(scwReq, nil", "s.client.Do(scwReq, &resp"),
        ):
            with self.subTest(before=before), self.assertRaises(InventoryError):
                s.project(files[s.ART].replace(before, after))


if __name__ == "__main__":
    cli = argparse.ArgumentParser(add_help=False)
    cli.add_argument("--control", type=Path, default=s.DIRECTORY)
    args, rest = cli.parse_known_args()
    CONTROL = args.control
    unittest.main(argv=[sys.argv[0], *rest])
