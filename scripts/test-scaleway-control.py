#!/usr/bin/env python3
"""Regressions for typed control generation and its offline correspondence check."""
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import check_scaleway_control_execution as runtime
from generate_scaleway_control import reconcile
from scaleway_catalog.emit import descriptor, page, quote, rule
from scaleway_catalog.patterns import table
from scaleway_catalog.project import Projection, body_type
from scaleway_catalog.schema import Model, Property, Type, Types, size, unwrap
from scaleway_source_fetch import InventoryError


class ExecutionLinks(unittest.TestCase):
    key = "test/v1/Api/Fixture"
    test_name = "control::api::tests::sample::fixture"
    bindings = {key:dict(owner=14,contract_sha256="0"*64,modes=list(runtime.MODES))}

    def test_only_a_complete_exchange_in_every_executor_counts(self):
        hits = [f"SCW-EXCHANGE {self.key} {mode} {self.test_name}" for mode in runtime.MODES]
        self.assertEqual(runtime.observe(hits, self.bindings), {self.key:[self.test_name]})
        for invalid in [[], hits[:2], [hits[0]]*3, hits+[hits[1]+"_other"],
                        hits+[hits[0].replace("blocking","unknown")],
                        hits+[hits[0].replace("Fixture","unknown")],
                        hits+[hits[0].replace("control::","other::")]]:
            with self.subTest(invalid=invalid), self.assertRaises(InventoryError):
                runtime.observe(invalid,self.bindings)

    def test_report_digest_owner_and_modes_cannot_go_stale(self):
        data = runtime.rows({self.key:[self.test_name]}, self.bindings)
        with TemporaryDirectory() as temp, patch.object(runtime,"REPORT",Path(temp)/"report"):
            runtime.REPORT.write_bytes(data)
            self.assertEqual(runtime.verified(self.bindings), self.bindings)
            for bad in [data*2, b"",data.replace(b"14",b"15"),
                        data.replace(b"blocking",b"send"),data.replace(b"000",b"111")]:
                runtime.REPORT.write_bytes(bad)
                with self.assertRaises(InventoryError):
                    runtime.verified(self.bindings)


class ProjectionTests(unittest.TestCase):
    def test_cursor_total_evidence_is_not_assumed_from_the_page_style(self):
        cursor = dict(style="PageToken", field="servers", maximum=100, kind="Array")
        for expected in ("Body", "Absent"):
            self.assertIn("Total::" + expected, page(dict(cursor, total=expected)))
        with self.assertRaises(InventoryError):
            page(dict(cursor, total="Guess"))

    def test_unknown_constraints_are_not_treated_as_advice(self):
        for raw in [
            {"type": "string", "minProperties": 1},
            {"type": "integer", "enum": [42]},
            {"type": "string", "minimum": 1},
            {"type": "number", "maximum": 2},
            {"type": "integer", "pattern": "x"},
            {"type": "string", "contentEncoding": "base32"},
            {"type": "string", "oneOf": []},
            {"type": "string", "items": {"type": "integer"}},
            {"type": ["integer", "string"]},
            {"anyOf": [{"type":"string"},{"type":"null"}], "pattern":"x"},
            {"$ref": "#/components/schemas/Test", "maxLength":5},
        ]:
            with self.subTest(raw=raw), self.assertRaises(InventoryError):
                unwrap({}, raw)

    def test_field_options_are_preserved(self):
        raw = {"type":["string","null"], "minLength":1,"maxLength":10,
               "pattern":"^a","enum":["a","abc"]}
        kind = Types(set()).kind({},raw,"test","Demo",True,0)
        self.assertEqual(kind, Type("String",True,None,"^a",1,10,("a","abc")))
        patterns = set()
        spelling = rule(kind,patterns)
        self.assertEqual(patterns, {"^a"})
        for prop in ['"abc"', 'nullable: true', 'lower: Some(1)', 'upper: Some(10)', 'include_bytes!']:
            self.assertIn(prop,spelling)

    def test_bad_scalars_or_maps_fail_compilation(self):
        for node in [{"type":"integer","format":"u4"},
                     {"type":"string","enum":[None]},
                     {"type":"object","additionalProperties":True}]:
            with self.subTest(node=node), self.assertRaises(InventoryError):
                Types(set()).kind({},node,"test","Demo",True,0)
        with self.assertRaises(InventoryError):
            size({"a":1,"b":2},"a","b")
        with self.assertRaises(InventoryError):
            size({"a":True},"a")

    def test_bad_substitution_and_parameter_encoding(self):
        raw = {"name":"id","in":"path","required":True,"schema":{"type":"string"}}
        for changes in [{"in":"cookie"},{"name":"wrong"},{"required":False},{"explode":False}]:
            with self.subTest(changes=changes), self.assertRaises(InventoryError):
                Projection([]).inputs({"paths":{"/{id}":{}}},"id","/{id}","GET",
                                      {"operationId":"Get","parameters":[raw|changes]})

    def test_required_fields_retained_in_constructor_with_unambiguous_names(self):
        model = Model("Sample","fields",builder="request")
        model.append(Property("id","Path",Type("String"),True,""))
        node = {"type":"object","properties":{
            "id":{"type":"string","x-python-required":True},
            "type":{"type":"boolean"},
            "optional":{"type":"string"},
        },"required":["type"]}
        Types(set()).properties(model,{},node,True,set())
        constructor = descriptor(model,set()).split("constructor!")[1]
        self.assertIn("body_id: sdk::Text = BODY_ID",constructor)
        self.assertIn("type_: bool = TYPE_",constructor)
        self.assertNotIn("optional",constructor)
        with self.assertRaises(InventoryError):
            model.append(Property("id","Path",Type("String"),True,""))
        with self.assertRaises(InventoryError):
            Types(set()).properties(Model("Test",""),{},node,True,{"missing"})

    def test_unimplemented_body_media_and_combinations(self):
        for content in [{"text/xml":{}},{"application/json":{},"*/*":{}}]:
            with self.subTest(content=content), self.assertRaises(InventoryError):
                body_type({},{"content":content})
        for choice in [[{"required":["unknown"]}],[{"required":["a","b"]}]]:
            with self.assertRaises(InventoryError):
                Types(set()).properties(Model("Choice",""),{},{"oneOf":choice},True,set())
        with self.assertRaises(InventoryError):
            quote('wire\nname')

    def test_many_required_values_use_named_fields(self):
        model = Model("Ports","example",builder="object")
        for index in range(7):
            model.append(Property(f"port_{index}","Body",Type("U32"),True,""))
        self.assertNotIn("PortsFields", descriptor(model,set()))
        model.append(Property("port_7","Body",Type("U32"),True,""))
        self.assertIn("Ports, object, PortsFields;", descriptor(model,set()))

    def test_invalid_pattern_machine_rejected(self):
        self.assertEqual(len(table([0]*256,[0],[0])),260)
        for args in [([0]*255,[0],[0]),([0]*256,[1],[0]),([0]*256,[0],[]),
                     ([0]*256,[0],[1]),([0]*255+[2],[0],[0])]:
            with self.subTest(args=args), self.assertRaises(InventoryError):
                table(*args)

    def test_generated_directory_must_be_exact(self):
        with TemporaryDirectory() as temp:
            path = Path(temp)
            model = {"module/part_0.rs":b"model\n", "a.dfa":b"\0"}
            reconcile(path,model,True)
            reconcile(path,model)
            for changed in [{},model|{"a.dfa":b"x"},model|{"missing.rs":b"mod"},
                            model|{"../file.rs":b"out"},model|{"x.rs":b"\n"*501}]:
                with self.assertRaises(InventoryError):
                    reconcile(path,changed)
            (path/"alias").symlink_to(path/"a.dfa")
            with self.assertRaises(InventoryError):
                reconcile(path,model,True)


if __name__=="__main__":
    unittest.main()
