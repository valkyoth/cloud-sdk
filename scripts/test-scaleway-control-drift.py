#!/usr/bin/env python3
"""Offline mutation, comparison, and source-boundary tests for control drift."""

from contextlib import redirect_stderr, redirect_stdout
import copy
from decimal import Decimal
import gzip
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import scaleway_control_drift as drift
from scaleway_control_report import Profile, Review, differences, fingerprint
from scaleway_control_sdk import SDK_REF, SDK_RELEASES, observe_sdk, releases, tree_profile
from scaleway_discovery import INDEX, discover, index_sources
from scaleway_inventory import operations, parse_schema, sdk_families
from scaleway_source_fetch import InventoryError, SDK_REVISION, SDK_TREE

BUNDLE = "https://www.scaleway.com/en/developers/assets/entry.client-123.js"
INDEX_PAGE = b'''<script type="module" src="/en/developers/assets/entry.client-123.js"></script>
    <a href="/en/developers/api/instance">Instance</a>
    <main>v1.100.0 <p>Request limit: 42</p></main>'''
SPEC = b"openapi/openapi/scaleway.instance.v1.Api.yml"
ROW = b'{category:"Compute",label:"Instance",route:"/api/instance",specFile:"' + SPEC + b'"}'
INPUT = b'{path:"v1",label:"v1",input:"' + SPEC + b'"}'
REGISTRY = b'{type:"file",input:[' + INPUT + b'],path:"/api/instance"}'
PROCESSED = (b'{type:"file",input:[{path:"v1",version:"v1",downloadUrl:"/en/developers/api/instance/v1/schema.yml",'
             b'label:"v1",input:"/build/api-instance-scaleway.instance.v1.Api.yml.js",'
             b'hasUntaggedOperations:!1,tagPages:["list"]}],path:"/api/instance"}')
CATALOG = b"let x=[" + ROW + b"],y=[" + REGISTRY + b"];"
YAML = b'''openapi: 3.1.0
info: {version: v1, title: Instance}
servers: [{url: "https://api.scaleway.com"}]
security: [{auth: []}]
components:
  securitySchemes:
    auth: {type: apiKey, in: header, name: X-Auth-Token}
  schemas:
    Result:
      type: object
      required: [name]
      properties:
        name: {type: string, nullable: true, description: note}
        choice: {oneOf: [{type: string}, {type: integer}]}
        limit: {type: number, default: 1, maximum: 1.00000000000000000001}
paths:
  /zones/{zone}/examples:
    get:
      operationId: ListExamples
      responses:
        '200':
          description: success
          content:
            application/json:
              schema: {$ref: "#/components/schemas/Result"}
'''
SCHEMA = INDEX + "/instance/v1/schema.yml"
SINCE = "2026-09-26T18:46:29.886517+00:00"
HEAD = "b" * 40


def tree(revision=SDK_REVISION, package="api/instance/v1/instance_sdk.go"):
    return {"sha": revision, "truncated": False, "tree": [
        {"path": path, "type": "blob", "mode": "100644", "size": 20, "sha": "a" * 40}
        for path in [package, "CHANGELOG.md"]]}


def release(tag="v1.0.0-beta.37", date="2026-07-31"):
    return {"tag_name": tag, "body": "do-not-print", "draft": False, "prerelease": False,
            "published_at": date + "T08:28:52Z"}


def documents():
    return {INDEX: INDEX_PAGE, BUNDLE: CATALOG, SCHEMA: YAML}


def metadata():
    ref = {"ref": "refs/heads/main", "object": {"type": "commit", "sha": SDK_REVISION}}
    return {SDK_TREE: json.dumps(tree()).encode(), drift.BILLING: b"Package billing /billing/v2/",
            SDK_REF: json.dumps(ref).encode(), SDK_RELEASES: json.dumps([release()]).encode()}


def project(data):
    return drift.documentation(data.__getitem__)[0]


def compare(data, old=None):
    review = Review()
    report = review.compare(old or project(documents()), project(data))
    return report, "\n".join(review.lines)


class DiscoveryTests(unittest.TestCase):
    def test_literal_forms_and_versioned_links(self):
        for quote in [b"'", b'"', bytes([96])]:
            with self.subTest(quote=quote):
                raw = (CATALOG + PROCESSED).replace(b'"', quote)
                page = INDEX_PAGE.replace(b"/en/developers/api/instance", (INDEX + "/instance/v1/#list").encode())
                _, links, _ = index_sources(page)
                self.assertEqual(links, {"/api/instance/v1"})
                self.assertEqual(discover(raw, links)[0]["version"], "v1")
                with self.assertRaises(InventoryError):
                    discover(raw, {"/api/instance/v2"})

    def test_reject_partial_or_conflicting_registries(self):
        for mutation in [
            CATALOG + PROCESSED + PROCESSED, CATALOG + PROCESSED.replace(b'/v1/', b'/v2/'),
            CATALOG + PROCESSED.replace(b'version:"v1"', b'version:"v3"'),
            CATALOG + PROCESSED.replace(b"/en/developers", b"https://untrusted.invalid"),
            CATALOG + PROCESSED.replace(b"Api.yml.js", b"Other.yml.js"),
            CATALOG.replace(INPUT, INPUT + b",{unexpected:1}"),
            CATALOG.replace(INPUT, INPUT + b"," + INPUT),
            CATALOG.replace(b"Instance", b"$" + b"{f()}"),
            CATALOG.replace(b"/api/instance", b"/api/two//parts"),
            CATALOG.replace(ROW, ROW + b"," + ROW.replace(b"/instance", b"/instance/")),
            CATALOG + b'x={specFile:"missing"}',
        ]:
            with self.subTest(mutation=mutation), self.assertRaises(InventoryError):
                discover(mutation, {"/api/instance"})

    def test_new_family_and_version_without_ownership(self):
        value = documents()
        def migrate(item):
            return item.replace(b"instance", b"feature").replace(b"v1", b"v2beta1")

        value[BUNDLE] = CATALOG.replace(ROW, ROW + b"," + migrate(ROW)) + migrate(REGISTRY)
        value[INDEX + "/feature/v2beta1/schema.yml"] = migrate(YAML)
        report, text = compare(value)
        self.assertIn("family/feature", text)
        self.assertIn("/api/feature/v2beta1 GET /zones/{zone}/examples", text)
        self.assertEqual(report["result"], "drift")
        entry = {"family": "feature", "version": "v2beta1"}
        schema = parse_schema(migrate(YAML))
        with self.assertRaises(InventoryError):
            operations(entry, schema)
        self.assertEqual(operations(entry, schema, allow_unassigned=True)[0]["owner_candidates"], [])

    def test_visibility_and_build_differ_from_policy(self):
        data = documents()
        data[BUNDLE] = CATALOG.replace(b'label:"Instance"', b'label:"Instance",visibility:"unlisted"')
        _, text = compare(data)
        self.assertIn("/visibility", text)
        data = documents()
        data[INDEX] = INDEX_PAGE.replace(b"v1.100.0", b"v1.101.0")
        _, text = compare(data)
        self.assertIn("documentation-build", text)
        self.assertNotIn("index-policy", text)
        data[INDEX] = INDEX_PAGE.replace(b"42", b"99")
        _, text = compare(data)
        self.assertIn("index-policy", text)
        self.assertNotIn("Request limit", text)



class SchemaTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.old = project(documents())

    def test_equal_and_reformatted_schemas(self):
        report, text = compare(documents(), self.old)
        self.assertEqual((report["result"], text), ("clean", ""))
        data = documents()
        data[SCHEMA] = YAML.replace(b"type: string, nullable: true", b"nullable: true, type: string") + b"# note\n"
        report, text = compare(data, self.old)
        self.assertEqual(len(report["changes"]), 1)
        self.assertEqual(report["changes"][0]["severity"], "blocking")
        self.assertIn("bytes only", text)

    def test_exact_nested_differences(self):
        for before, after, pointer in [
            (b"[name]", b"[name, choice]", "/required/1"),
            (b"nullable: true", b"nullable: false", "/properties/name/nullable"),
            (b"default: 1", b"default: true", "/properties/limit/default"),
            (b"000001}", b"000009}", "/properties/limit/maximum"),
            (b"oneOf", b"allOf", "/properties/choice/allOf"),
            (b"type: integer", b"type: boolean", "/properties/choice/oneOf/1/type"),
            (b"type: object", b"type: object\n      x-test: abc", "/x-test"),
            (b"choice: {", b"optional: {type: string}\n        choice: {", "/properties/optional"),
            (b"'200'", b"'204'", "/responses/204"),
            (b"application/json", b"text/plain", "/content/text~1plain"),
            (b"X-Auth-Token", b"x-other", "/components/securitySchemes/auth/name"),
            (b"scaleway.com", b"example.org", "/servers/0/url"),
            (b"operationId:", b"deprecated: true\n      operationId:", "/get/deprecated"),
            (b"ListExamples", b"AllExamples", "/get/operationId"),
        ]:
            with self.subTest(pointer=pointer):
                data = documents()
                data[SCHEMA] = YAML.replace(before, after)
                report, text = compare(data, self.old)
                self.assertIn(pointer, text)
                self.assertTrue(all(c["severity"] == "blocking" for c in report["changes"]))
                self.assertNotIn("X-Auth-Token", text)

    def test_docs_only_change_is_reviewable_without_body(self):
        data = documents()
        data[SCHEMA] = YAML.replace(b"description: note", b"description: do-not-print")
        report, text = compare(data, self.old)
        self.assertIn("changed prose /components/schemas/Result/properties/name/description", text)
        self.assertNotIn("do-not-print", text + json.dumps(report))

    def test_moved_operation_is_added_and_removed(self):
        data = documents()
        data[SCHEMA] = YAML.replace(b"zones/{zone}", b"regions/{region}")
        _, text = compare(data, self.old)
        self.assertIn("added operations /api/instance/v1 GET /regions/{region}/examples", text)
        self.assertIn("removed operations /api/instance/v1 GET /zones/{zone}/examples", text)

    def test_no_type_confusion_and_safe_pointers(self):
        scalars = [None, 1, True, Decimal("1.0"), Decimal("1.00"), "1.0", ["decimal", "1.0"]]
        self.assertEqual(len({fingerprint(v) for v in scalars}), len(scalars))
        self.assertEqual(list(differences({"a~/b": 1}, {"a~/b": True})),
                         [("changed", "/a~0~1b", False)])
        self.assertIn("key-sha256:", list(differences({}, {"line\nbreak": True}))[0][1])
        with self.assertRaises(InventoryError):
            list(differences({}, {}, "/" * 2048))

    def test_report_and_model_limits(self):
        review = Review()
        for bad in ["x" * 2049, "\ncontrol", "\x1b"]:
            with self.assertRaises(InventoryError):
                review.append(bad)
        with patch("scaleway_control_report.MAX_DETAILS", 0), self.assertRaises(InventoryError):
            Review().append("x")
        with patch("scaleway_control_report.MAX_DOCUMENT_BYTES", 1), self.assertRaises(InventoryError):
            self.old.document()
        with patch("scaleway_control_report.MAX_ROWS_PER_CATEGORY", 0), self.assertRaises(InventoryError):
            Profile("0" * 64).add("schemas", "one", {})


class SDKTests(unittest.TestCase):
    def test_sdk_alias_and_tree_changes(self):
        self.assertEqual(sdk_families(tree(package="api/vpcgw/v1/vpcgw_sdk.go")), {("vpc_gw", "v1")})
        left = tree_profile("0" * 64, tree(), SDK_REVISION, [{"family": "instance", "version": "v1"}])
        current = tree(HEAD, "api/feature/v1alpha2/feature_sdk.go")
        current["tree"][1]["sha"] = "9" * 40
        right = tree_profile("0" * 64, current, HEAD, [])
        review = Review()
        review.compare(left, right)
        text = "\n".join(review.lines)
        for expected in ["added schemas SDK-only feature v1alpha2", "removed schemas sdk/version/instance/v1",
                         "changed schemas sdk/changelog.md", "added schemas sdk/api/feature/"]:
            self.assertIn(expected, text)

    def test_incomplete_sdk_evidence(self):
        for value in [tree(HEAD), dict(tree(), truncated=True), tree(package="api/old/v01/old_sdk.go"),
                      dict(tree(), tree=tree()["tree"][:1]), dict(tree(), tree=tree()["tree"] * 2),
                      dict(tree(), tree=[None]), dict(tree(), tree=[{"path": "api/old/v1/old_sdk.go"}])]:
            with self.subTest(value=value), self.assertRaises(InventoryError):
                tree_profile("0" * 64, value, SDK_REVISION, [])

    def test_sdk_ref_uses_only_constructed_tree_url(self):
        data = metadata()
        ref = json.loads(data[SDK_REF])
        ref["object"].update(sha=HEAD, url="https://invalid.example")
        data[SDK_REF] = json.dumps(ref).encode()
        data[SDK_TREE.replace(SDK_REVISION, HEAD)] = json.dumps(tree(HEAD)).encode()
        baseline = {"sources": [{"sha256": "0" * 64}], "observed_at": SINCE}
        observe_sdk(data.__getitem__, baseline, tree(), [])
        for bad in ["A" * 40, "../url", HEAD + "?", "", True, None, SDK_REVISION[:-1]]:
            ref["object"]["sha"] = bad
            data[SDK_REF] = json.dumps(ref).encode()
            with self.subTest(bad=bad), self.assertRaises(InventoryError):
                observe_sdk(data.__getitem__, baseline, tree(), [])

    def test_release_changelog_must_overlap_and_never_emit_body(self):
        recent = release("v1.38.0", "2026-10-06")
        left, right = Profile("0" * 64), Profile("0" * 64)
        releases(left, json.dumps([release()]).encode(), SINCE)
        releases(right, json.dumps([recent, release()]).encode(), SINCE)
        review = Review()
        report = review.compare(left, right)
        self.assertIn("SDK release v1.38.0", review.lines[0])
        self.assertNotIn("do-not-print", str(report) + str(review.lines))
        for bad in [None, [], [recent], [release()] * 31, [release(), release()], [None],
                    [dict(release(), draft=True)], [dict(release(), body="")],
                    [dict(release(), tag_name="v1\nstuff")], [dict(release(), published_at="invalid")]]:
            with self.subTest(bad=bad), self.assertRaises(InventoryError):
                releases(Profile("0" * 64), json.dumps(bad).encode(), SINCE)



class CommandTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        # A C1 capture, without unresolved candidates, exercises the real clean path.
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            data = documents() | metadata()
            with patch("check_scaleway_inventory.fetch", side_effect=lambda url, *_a, **_kw: data[url]), \
                    redirect_stdout(io.StringIO()):
                baseline = drift.observe(drift.Sources(directory, capture=True))
            baseline["observed_at"] = SINCE
            (directory / "inventory.json").write_bytes(json.dumps(baseline).encode())
            cls.locked = drift.baseline(directory)

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.capture = Path(tmp.name) / "preview"
        self.data = documents() | metadata()
        self.expected = self.locked

    def command(self, *args):
        def fetch(url, limit, timeout):
            if "--fetch" not in args:
                raise AssertionError("offline command attempted a network request")
            self.assertGreater(limit, 0)
            self.assertGreater(timeout, 0)
            response = self.data[url]
            if isinstance(response, Exception):
                raise response
            return response

        out, err = io.StringIO(), io.StringIO()
        with patch("check_scaleway_inventory.fetch", side_effect=fetch), \
                patch.object(drift, "baseline", return_value=self.expected), \
                patch.object(drift, "build_parser"), redirect_stdout(out), redirect_stderr(err):
            code = drift.main(list(args))
        return code, out.getvalue(), err.getvalue()

    def test_complete_live_capture_then_offline_replay(self):
        self.assertEqual(self.command("--fetch")[0], 0)
        self.data[SCHEMA] = YAML.replace(b"ListExamples", b"GetExamples")
        self.assertEqual(self.command("--fetch", "--capture", str(self.capture))[0], 1)
        self.assertFalse((self.capture / "inventory.json").exists())
        code, out, err = self.command("--compare", str(self.capture))
        self.assertEqual((code, err), (1, ""))
        self.assertIn("(ListExamples) ->", out)
        self.assertIn("GetExamples", out)
        self.assertIn("/operationId", out)
        before = (self.capture / drift.MANIFEST).read_bytes()
        self.assertEqual(self.command("--fetch", "--capture", str(self.capture))[0], 2)
        self.assertEqual((self.capture / drift.MANIFEST).read_bytes(), before)

    def test_404_slow_read_or_discovery_error_cannot_complete(self):
        for index, (url, failure) in enumerate([
            (INDEX, InventoryError("403 private detail")), (SCHEMA, InventoryError("404 private detail")),
            (SDK_RELEASES, TimeoutError("slow private detail")), (BUNDLE, b"incomplete private detail"),
            (SDK_REF, b"not-json"), (SCHEMA, YAML + b"bad: {$ref: external}\n"),
            (SDK_TREE, b'{"tree":[],"tree":[]}'), (drift.BILLING, b"not the SDK"),
        ]):
            self.data = documents() | metadata() | {url: failure}
            folder = self.capture.with_name(f"attempt{index}")
            with self.subTest(url=url):
                code, out, err = self.command("--fetch", "--capture", str(folder))
                self.assertEqual(code, 2)
                self.assertIn("incomplete", err)
                self.assertNotIn("private detail", out + err)
                self.assertFalse((folder / drift.MANIFEST).exists())
                if url == INDEX:
                    self.assertIn("locked catalog only", err)
                    self.assertIn("Official SDK:", out)

    def test_observation_membership_size_and_digest(self):
        self.assertEqual(self.command("--fetch", "--capture", str(self.capture))[0], 0)
        path = self.capture / drift.MANIFEST
        manifest = json.loads(path.read_bytes())
        sources = manifest["sources"]
        first = sources[0]
        for rows in [sources[::-1], sources[1:], sources + sources[:1], sources * 256,
                     [dict(first, size_bytes=True)] + sources[1:],
                     [dict(first, sha256="0" * 64)] + sources[1:]]:
            path.write_bytes(json.dumps(dict(manifest, sources=rows)).encode())
            self.assertEqual(self.command("--compare", str(self.capture))[0], 2)
        path.write_bytes(json.dumps(manifest).encode())
        archive = self.capture / "sources" / f"{first['sha256']}.gz"
        archive.write_bytes(gzip.compress(b"tamper"))
        self.assertEqual(self.command("--compare", str(self.capture))[0], 2)

    def test_disallow_capture_into_accepted_tree_or_link(self):
        with self.assertRaises(InventoryError):
            drift.Candidate(capture=drift.DIRECTORY / "preview")
        self.capture.symlink_to(drift.DIRECTORY, target_is_directory=True)
        self.assertEqual(self.command("--fetch", "--capture", str(self.capture))[0], 2)
        self.assertEqual(self.command("--compare", str(self.capture))[0], 2)

    def test_deadline_and_visible_followups(self):
        plan = drift.Candidate()
        plan.sources.started -= 1801
        with self.assertRaises(InventoryError):
            plan.finish()
        expected = copy.deepcopy(self.locked[0])
        expected["entries"][0]["disposition"] = "unresolved"
        self.expected = expected, *self.locked[1:]
        code, text, _ = self.command("--fetch")
        self.assertEqual(code, 1)
        self.assertIn("no checkpoint allowance", text)

    def test_approved_baseline_replay_has_no_live_reads(self):
        with patch("check_scaleway_inventory.fetch", side_effect=AssertionError):
            inventory, docs, sdk = drift.baseline()
        self.assertEqual(len(inventory["entries"]), len(docs.schemas) + sum(
            "href" in row for row in inventory["entries"]))
        self.assertEqual(len(docs.contracts["operations"]),
                         sum(len(e["operations"]) for e in inventory["entries"]))
        self.assertTrue(sdk.contracts["schemas"])


if __name__ == "__main__":
    drift.build_parser()
    unittest.main()
