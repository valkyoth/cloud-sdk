#!/usr/bin/env python3
"""Offline C76 mutations: exercise source, projection and emitted syntax independently."""
from __future__ import annotations

from copy import deepcopy
from dataclasses import replace
import os
import unittest
from unittest.mock import patch

import check_scaleway_projections as check
import generate_scaleway_control as cat
from scaleway_catalog.emit import descriptor, operation
from scaleway_catalog.project import Projection
from scaleway_catalog.schema import Type
from scaleway_field_graph import fingerprint
from scaleway_ownership import operation_key
from scaleway_pagination import deref
from scaleway_projection_fields import Fields
from scaleway_projection_graph import bind
import scaleway_projection_nulls as nulls
from scaleway_projection_operations import JSON, RAW_GET, RAW_SET, audit, original, request, response
import scaleway_projection_rust as rust
from scaleway_source_fetch import InventoryError
from scaleway_supplement_types import ANNOTATION

ACCOUNT = "account/v3/ProjectApi/"
LIST = ACCOUNT + "ListProjects"
CREATE = ACCOUNT + "CreateProject"
DELETE = ACCOUNT + "DeleteProject"
MAP = "baremetal/v3/PrivateNetworkApi/SetServerPrivateNetworks"
CHOICE = "file/v1alpha1/Api/ListSnapshots"
CSV = "instance/v1/Api/ListServers"
RECURSIVE = "dedibox/v1/Api/CreateFailoverIPs"
BYTES = "key_manager/v1alpha1/Api/Encrypt"
PROCESS = "qaas/v1alpha1/Api/CreateProcess"
SDK = "artifactregistry/v1alpha1/Api/ListRegistries"
EMPTY = "instance/v1/Api/ApplyBlockMigration"
POLICY = "iam/v1alpha1/Api/CreatePolicy"
CASES = {LIST, CREATE, DELETE, MAP, CHOICE, CSV, RECURSIVE, BYTES, PROCESS, SDK, EMPTY, RAW_GET, RAW_SET, POLICY}
CASES.update({nulls.METAL, nulls.VPC, nulls.DNS, nulls.REPORT})


def member(model, name):
    field, = [f for f in model.fields if f.name == name]
    return field


class PublishedCounts(unittest.TestCase):
    def test_exact_metrics_not_just_overall_total(self):
        baseline = "| Measure | Count |\n| --- | ---: |\n| Members | 1,050 / 6 |\n\nDetails"
        counts = {"requests": 1050, "responses": 6}
        with patch.object(check, "BASELINE", {"Members": "requests responses"}):
            check.check_baseline(baseline, counts)
            for wrong in (
                baseline.replace("1,050 / 6", "1,051 / 5"),
                baseline.replace("Members", "Models"),
                baseline.replace("\n\n", "\n| Members | 1,050 / 6 |\n\n"),
                baseline + "\n" + baseline,
                "",
            ):
                with self.subTest(wrong=wrong), self.assertRaises(ValueError):
                    check.check_baseline(wrong, counts)


class Projections(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        os.environ["CARGO_NET_OFFLINE"] = "true"
        cat.build_parser()
        cls.binary = rust.tool()
        cls.ledger = check.read_ledger()
        cls.cases = {}
        for entry, source, mapped in check.sources():
            namespace = None
            for row in entry["operations"]:
                key = operation_key(entry, row)
                if key in CASES:
                    if key in nulls.GRAPHS:
                        # Shared namespace order determines the VPC input/output suffix.
                        if namespace is None:
                            namespace = Projection([(entry, mapped, op, cls.ledger[operation_key(entry, op)])
                                                    for op in entry["operations"]])
                        block = namespace
                    else:
                        block = Projection([(entry, mapped, row, cls.ledger[key])])
                    call, = [c for c in block.calls if c.wire["id"] == key]
                    cls.cases[key] = (entry, mapped, row, call, block.models, source)
        check.same("mutation fixtures", CASES, cls.cases)

    def case(self, key):
        e, mapped, row, call, models, source = self.cases[key]
        call, models = deepcopy((call, models))
        return e, mapped, row, call, models, source

    def envelope(self, key):
        _, schema, row, call, models, _ = self.case(key)
        op = deepcopy(schema["paths"][row["path"]][row["method"].lower()])
        return Fields(key, schema, models), call, op

    def invalid(self, pattern):
        return self.assertRaisesRegex(InventoryError, pattern)

    def test_existing_real_fixtures(self):
        for key in sorted(CASES):
            with self.subTest(operation=key):
                case = self.case(key)
                fields, record = audit(*case)
                bind(fields, case[-1], record)
                self.assertEqual(record["id"], key)
                self.assertGreater(len(fields.rows), 0)
                self.assertEqual(fields.counts["operations"], 1)

    def test_no_inactive_or_model_only_rows(self):
        ledger = deepcopy(self.ledger)
        self.assertIn(LIST, check.admitted(ledger))
        ledger[LIST]["owner"] = None
        with self.invalid("disagree"):
            check.admitted(ledger)
        with self.invalid("declared control operations"):
            check.declarations({}, self.ledger)
        with self.invalid("model-only"):
            check.declarations({("unused",): Projection([])}, self.ledger)

    def test_missing_optional_input_and_output(self):
        for key, model, name in (
            (LIST, "ListProjects", "name"),
            (CREATE, "CreateProject", "description"),
            (LIST, "ListProjectsResponse", "total_count"),
            (LIST, "Project", "created_at"),
            (LIST, "Qualification", "host_website"),
        ):
            with self.subTest(model=model, name=name):
                case = self.case(key)
                target = case[4][model]
                field = member(target, name)
                self.assertFalse(field.required)
                target.fields.remove(field)
                with self.invalid(name):
                    audit(*case)

    def test_same_size_wrong_fields_and_order(self):
        for attr, replacement, expected in (
            ("name", "project_name", "missing"),
            ("where", "Query", "missing"),
            ("prop", "WRONG", "inaccessible"),
            ("required", True, "presence"),
        ):
            case = self.case(CREATE)
            setattr(member(case[3].model, "description"), attr, replacement)
            with self.invalid(expected):
                audit(*case)
        case = self.case(CREATE)
        case[3].model.fields.reverse()
        with self.invalid("order"):
            audit(*case)

    def test_missing_conditionals_and_constructors(self):
        for key in (CHOICE, SDK):
            case = self.case(key)
            self.assertTrue(case[3].model.mandatory)
            case[3].model.mandatory.clear()
            with self.invalid("mandatory choices"):
                audit(*case)
        case = self.case(CREATE)
        case[3].model.builder = None
        with self.invalid("constructor"):
            audit(*case)
        case = self.case(CREATE)
        member(case[3].model, "name").required = False
        with self.invalid("presence"):
            audit(*case)

    def test_distinct_presence_nullability_and_constraints(self):
        for model, name, attr, replacement in (
            ("Project", "created_at", "optional", False),
            ("Project", "name", "optional", True),
            ("Project", "id", "kind", "String"),
            ("Project", "status", "choices", ()),
            ("ListProjects", "name", "pattern", None),
            ("ListProjects", "page_size", "maximum", 10),
        ):
            with self.subTest(field=name):
                case = self.case(LIST)
                setattr(member(case[4][model], name).kind, attr, replacement)
                with self.invalid(name):
                    audit(*case)

    def test_collections_and_special_tags(self):
        for key, name, replacement in (
            (CSV, "tags", Type("String")),
            (BYTES, "associated_data", Type("String")),
            (LIST, "project_ids", Type("List", nested=Type("Boolean"))),
        ):
            case = self.case(key)
            member(case[3].model, name).kind = replacement
            with self.invalid(name):
                audit(*case)
        case = self.case(MAP)
        value = member(case[3].model, "per_private_network_ipam_ip_ids").kind.nested
        self.assertTrue(value.optional)
        value.optional = False
        with self.invalid("additionalProperties: nullability"):
            audit(*case)

    def test_wrong_nested_response_and_recursive_back_edges(self):
        case = self.case(LIST)
        projects = member(case[4][case[3].output], "projects")
        projects.kind.nested.nested = "Qualification"
        with self.invalid("reference target"):
            audit(*case)
        case = self.case(RECURSIVE)
        fields, _ = audit(*case)
        self.assertGreater(fields.counts["back_edges"], 0)
        self.assertTrue(any("back_edge" in fact for fact in fields.rows.values()))

    def test_operation_routing_and_locality(self):
        for attribute, bad, expected in (
            ("places", ["global"], "routing"),
            ("output", "Missing", "missing output"),
            ("reply", "Json201", "expected Json200"),
            ("body", "Json", "request media"),
        ):
            case = self.case(CSV)
            setattr(case[3], attribute, bad)
            with self.invalid(expected):
                audit(*case)
        case = self.case(CSV)
        case[3].wire["required_modes"] = ["blocking"]
        with self.invalid("eligibility"):
            audit(*case)

    def test_new_source_member_without_new_model(self):
        # Alter the source shape without touching the model or any ledger hash.
        fields, call, op = self.envelope(LIST)
        fields.schema = deepcopy(fields.schema)
        reply = deref(fields.schema, op["responses"]["200"])
        target = deref(fields.schema, reply["content"][JSON]["schema"])
        target["properties"]["new_optional"] = {"type": ["string", "null"]}
        with self.invalid("new_optional"):
            response(fields, call, op, {})

    def test_graph_join_is_independent_of_model_walk(self):
        case = self.case(LIST)
        fields, record = audit(*case)
        fields.rows.pop("response/200/body/properties/total_count")
        with self.invalid("source positions missing.*total_count"):
            bind(fields, case[-1], record)
        case = self.case(POLICY)
        fields, record = audit(*case)
        item = fields.rows["request/body/properties/rules/items/properties/project_ids/items"]
        self.assertEqual(item["kind"], "Uuid")
        item["kind"] = "Boolean"
        with self.invalid("element lacks"):
            bind(fields, case[-1], record)

    def evidence(self, key):
        case = self.case(key)
        fields, record = audit(*case)
        bind(fields, case[-1], record)
        return fields, case[0], case[-1], case[2]

    def test_explicit_decisions_are_not_six_missing_nulls(self):
        actual = {}
        for key in nulls.GRAPHS:
            data = self.evidence(key)
            for path, decision in nulls.review(*data).items():
                actual[key, path.removeprefix(nulls.ROOT)] = decision["policy"]
                if key == nulls.VPC:
                    self.assertEqual(decision["null_constructor"], "AclRuleInput::without_description")
                    self.assertNotIn(path, data[0].limits)
                elif key == nulls.METAL:
                    self.assertEqual(decision["enum"], nulls.ZONES)
                    self.assertNotIn(path, data[0].limits)
                else:
                    self.assertTrue(decision["go"]["omitempty"])
                    self.assertEqual(data[0].limits[path], decision["policy"])
        self.assertEqual(actual, {
            (nulls.VPC, "rules/items/properties/description"): "explicit_null",
            (nulls.METAL, "common_configuration/properties/zone"): "enum_excludes_null",
            (nulls.DNS, "new_dns_zone"): "concrete_target",
            (nulls.REPORT, "date"): "concrete_date",
            (PROCESS, "platform_id"): "concrete_identity",
            (PROCESS, "application_id"): "concrete_identity",
        })

    def test_changed_required_null_set_or_symbol_fails(self):
        for (key, path), decision in nulls.DECISIONS.items():
            with self.subTest(key=key, field=path):
                data = self.evidence(key)
                fact = data[0].rows[path]
                for prop, replacement, error in (
                    ("presence", "optional", "stale"),
                    ("nullable", False, "stale"),
                    ("symbol", "OTHER", "representation"),
                    ("model", "Other", "representation"),
                    ("source_address", "other", "representation"),
                    ("choices", ("other",), "representation"),
                ):
                    saved, fact[prop] = fact[prop], replacement
                    with self.invalid(error):
                        nulls.review(*data)
                    fact[prop] = saved
                wrong = replace(decision, go_type="bool")
                with self.invalid("Go wire evidence"):
                    nulls.go_evidence(key, wrong, *data[1:], path.split("/")[-1])
        for key in (CREATE, PROCESS):
            data = self.evidence(key)
            data[0].rows[nulls.ROOT + "new"] = dict(location="Body", presence="schema", nullable=True)
            with self.invalid("unexpected.*new"):
                nulls.review(*data)

    def test_changed_source_graph_requires_new_decision(self):
        fields, entry, source, row = self.evidence(PROCESS)
        modified = deepcopy(source)
        modified["paths"][row["path"]]["post"]["description"] = "Default identities allowed"
        with self.invalid("source evidence"):
            nulls.review(fields, entry, modified, row)

    def test_new_stale_and_replaced_narrowings_are_rejected(self):
        rows = [[CREATE, nulls.ROOT + "name", "product"]]
        pin = fingerprint(rows)
        check.narrowed("presence", rows, pin)
        extra = [CREATE, nulls.ROOT + "description", "product"]
        for changed in ([], rows + [extra], [extra], [[CREATE, rows[0][1], "sdk_review"]]):
            with self.invalid("new or stale"):
                check.narrowed("presence", changed, pin)

    def test_new_product_requirement_despite_consistent_regeneration(self):
        baseline = check.local_decisions(self.evidence(PROCESS)[0])
        entry, mapped, row, _, _, source = self.case(PROCESS)
        for field in ("input", "tags"):
            with patch.dict(check.REQUIRED, {PROCESS: field}):
                block = Projection([(entry, mapped, row, self.ledger[PROCESS])])
                fields, record = audit(entry, mapped, row, block.calls[0], block.models, source)
                bind(fields, source, record)
                self.assertEqual(len(nulls.review(fields, entry, source, row)), 2)
                required, restricted = check.local_decisions(fields)
                with self.invalid("new or stale presence"):
                    check.narrowed("presence", required, fingerprint(sorted(baseline[0])))
                if field == "input":
                    with self.invalid("new or stale null"):
                        check.narrowed("null", restricted, fingerprint(sorted(baseline[1])))
                else:
                    self.assertEqual(restricted, baseline[1])

    def test_retained_annotation_cannot_hide_a_lossy_projection(self):
        source = {"type": ["array", "null"], "minItems": 1}
        mapped = source | {"items": {"type": "string"},
                           ANNOTATION: {"change": "items", "original": source}}
        self.assertEqual(original(mapped), source)
        for change in ({"type": "array"}, {"items": {"type": "boolean"}}, {"minItems": 0}):
            with self.invalid("lossy"):
                original(mapped | change)
        value = {"type": "string", "maxLength": 10}
        dictionary = {"type": "object", "properties": {"<key>": value}}
        mapped = {"type": "object", "additionalProperties": value,
                  ANNOTATION: {"change": "map", "original": dictionary}}
        self.assertEqual(original(mapped), dictionary)
        with self.invalid("lossy"):
            original(mapped | {"additionalProperties": {"type": "string"}})

    def test_status_variants_unrepresented_even_if_ledger_updated(self):
        for status in ("202", "404", "default"):
            fields, call, op = self.envelope(LIST)
            op["responses"][status] = {"description": "new status"}
            call.wire["responses"] = sorted(op["responses"])
            with self.invalid("status"):
                response(fields, call, op, {})
        fields, call, op = self.envelope(LIST)
        op["responses"] = {"201": op["responses"]["200"]}
        call.wire["responses"] = ["201"]
        with self.invalid("Json201"):
            response(fields, call, op, {})
        fields, call, op = self.envelope(DELETE)
        op["responses"].clear()
        with self.invalid("status"):
            response(fields, call, op, {})

    def test_response_headers_and_media_are_not_ignored(self):
        for key, update, error in (
            (LIST, {"headers": {"X-New": {"schema": {"type": "string"}}}}, "header"),
            (LIST, {"content": {JSON: {}, "text/plain": {}}}, "media variants"),
            (LIST, {"content": {}}, "unsupported reply"),
            (LIST, {"content": {"text/plain": {"schema": {}}}}, "unsupported reply"),
            (DELETE, {"content": {JSON: {"schema": {}}}}, "unsupported reply"),
        ):
            fields, call, op = self.envelope(key)
            status, = op["responses"]
            op["responses"][status] = deref(fields.schema, op["responses"][status]) | update
            with self.invalid(error):
                response(fields, call, op, {})

    def test_request_envelope_optional_or_changed(self):
        for update, error in (
            ({"required": False}, "optional"),
            ({"content": {}}, "incomplete"),
            ({"content": {JSON: {}, "multipart/form-data": {}}}, "media variants"),
            ({"content": {"text/plain": {"schema": {}}}}, "request media"),
            ({"content": {JSON: {"schema": {}, "encoding": {}}}}, "media encoding"),
        ):
            fields, call, op = self.envelope(CREATE)
            op["requestBody"] = deref(fields.schema, op["requestBody"]) | update
            with self.invalid(error):
                request(fields, call, op, [], {}, set())

    def test_distinct_final_status_sets_and_raw_exception(self):
        for key, codes in ((EMPTY, [200, 204]), (SDK, [200, 201]), (DELETE, [204]), (RAW_GET, [200])):
            _, record = audit(*self.case(key))
            self.assertEqual(record["response"]["final"], codes)
        case = self.case(RAW_GET)
        case[3].reply = "Json200"
        with self.invalid("Binary200"):
            audit(*case)
        case = self.case(RAW_SET)
        member(case[3].model, "bytes").required = False
        with self.invalid("mandatory raw"):
            audit(*case)
        fields, call, op = self.envelope(RAW_GET)
        fields.schema = deepcopy(fields.schema)
        fields.schema["components"]["schemas"]["scaleway.std.File"]["properties"]["more"] = {}
        with self.invalid("File bridge"):
            response(fields, call, op, {"200": "raw"})

    def test_emitter_cannot_drop_fields_or_retag_them(self):
        original = self.case(LIST)[3].model
        witness = rust.model(original)
        rust.compare(self.binary, LIST, witness, descriptor(original, set()).encode())
        for mode in ("drop", "nullable", "alias", "pattern", "type"):
            changed = deepcopy(original)
            field = member(changed, "name")
            if mode == "drop":
                changed.fields.remove(field)
            elif mode == "nullable":
                field.kind.optional = True
            elif mode == "alias":
                field.prop = "ALIAS"
            elif mode == "pattern":
                field.kind.pattern = None
            else:
                field.kind.kind = "Uuid"
            with self.invalid("Query.name"):
                rust.compare(self.binary, LIST, witness, descriptor(changed, set()).encode())

    def test_emitter_cannot_drop_constructor_or_change_operation(self):
        original = self.case(LIST)[3]
        changed = deepcopy(original.model)
        changed.builder = None
        with self.invalid("missing .*constructor"):
            rust.compare(self.binary, LIST, rust.model(original.model), descriptor(changed, set()).encode())
        witness = rust.operation(original)
        rust.compare(self.binary, LIST, witness, operation(original, set()).encode())
        for attr, value in (("reply", "Json201"), ("body", "Json"), ("output", "Project")):
            changed = deepcopy(original)
            setattr(changed, attr, value)
            with self.invalid("changed declaration"):
                rust.compare(self.binary, LIST, witness, operation(changed, set()).encode())
        for key, value in (("progress", {}), ("deprecated", True), ("stability", "experimental")):
            changed = deepcopy(original)
            changed.wire[key] = value
            with self.invalid("changed declaration"):
                rust.compare(self.binary, LIST, witness, operation(changed, set()).encode())

    def test_lookup_exports_do_not_count_as_operations(self):
        entry, mapped, row, call, _, _ = self.case(LIST)
        block = Projection([(entry, mapped, row, call.wire)])
        projects = {cat.module(entry): block}
        # A C75 lookup tree is not an interface, even with its own part files.
        files = cat.render(projects)
        files["mod.rs"] += b"\n#[cfg(feature = \"lookup\")] pub mod lookup;\n"
        files["lookup/mod.rs"] = b"mod part_0; pub use part_0::*;"
        files["lookup/part_0.rs"] = b"pub fn key() -> u32 { 14 }"
        if "catalogue_0.rs" not in files:
            files["mod.rs"] += b"mod catalogue_0; pub use catalogue_0::lookup;\n"
            files["catalogue_0.rs"] = b'#![cfg(feature = "lookup")]\npub fn lookup() -> Option<u32> { None }'
        rust.verify(projects, files)
        files["lookup/part_0.rs"] = operation(call, set()).encode()
        with self.invalid("outside interface parts"):
            rust.verify(projects, files)
        files["lookup/part_0.rs"] = b"pub fn key() -> u32 { 14 }"
        module = "/".join(cat.module(entry))
        files[module + "/mod.rs"] = b"mod part_0;"
        with self.invalid("missing unconditional binding"):
            rust.verify(projects, files)


if __name__ == "__main__":
    unittest.main()
