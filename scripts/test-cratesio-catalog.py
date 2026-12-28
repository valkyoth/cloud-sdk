#!/usr/bin/env python3
"""Offline fail-closed tests for catalog schema and fixture generation."""
import copy
import json

from generate_cratesio_catalog import OUTPUT, PATHS, expanded_example, projection, render


def rejected(call):
    try:
        call()
    except (ValueError, KeyError):
        return
    raise AssertionError("invalid catalog schema accepted")


def document():
    schemas = {
        "Version": {"type": "object", "required": ["id", "num", "crate"],
                    "properties": {"id": {"type": "integer", "example": 1},
                                   "num": {"type": "string", "example": "1.0.0"},
                                   "crate": {"type": "string", "example": "fixture"}}},
        "Keyword": {"example": {"keyword": "example"}},
        "Category": {"example": {"slug": "example"}},
    }
    paths = {}
    for name, path in PATHS.items():
        value = {"crates": [], "meta": {}} if name == "list_crates" else {
            "crate": {"id": "fixture", "name": "fixture"}}
        paths[path] = {"get": {"operationId": name, "responses": {
            "200": {"content": {"application/json": {"schema": {"example": value}}}}}}}
    return {"components": {"schemas": schemas}, "paths": paths}


def main():
    source = document()
    schemas = source["components"]["schemas"]
    schemas["NotableFile"] = {"type": "object"}
    parts = [{"$ref": "#/components/schemas/NotableFile"}, {"type": "object"}]
    assert "Node::Both" in projection(source, {"TARGET": {"allOf": parts}})
    for bad in (parts[:1], parts + [{}], list(reversed(parts)), [parts[0], {"type": "string"}]):
        rejected(lambda: projection(source, {"TARGET": {"allOf": bad}}))
    rejected(lambda: projection(source, {"TARGET": {"allOf": parts, "oneOf": []}}))
    schemas["NotableFilesAnalysis"] = {"oneOf": [{"type": "string"}]}
    rejected(lambda: projection(source, {"FILES": schemas["NotableFilesAnalysis"]}))
    positive = {"type": "integer", "format": "int64", "minimum": 1}
    assert "Node::PositiveInt64" in projection(document(), {"COUNT": positive})
    for change in ({"minimum": True}, {"minimum": 1.0}, {"minimum": 2}, {"type": "string"},
                   {"format": "int32"}, {"maximum": 10}, {"oneOf": []}, {"enum": [1]}):
        rejected(lambda: projection(document(), {"COUNT": positive | change}))
    one_of_constraints()
    enum_examples()
    source = document()
    table, fixtures = render(source)
    assert "Node::Object" in table and "Node::Integer" in table
    assert len(fixtures) == 3
    new = json.loads(fixtures["find_new_crate.json"])
    assert new["crate"]["name"] == new["versions"][0]["crate"] == "new"
    assert new["crate"]["default_version"] == new["versions"][0]["num"]
    assert json.loads(fixtures["list_crates.json"])["meta"] == {
        "total": 1, "next_page": None, "prev_page": None}
    assert render(source) == (table, fixtures)
    for constraint in (
        {"minimum": 0}, {"pattern": "a"}, {"allOf": []},
        {"propertyNames": {"pattern": "a"}}, {"additionalProperties": False},
        {"format": "unreviewed"}, {"type": ["integer", "string"]},
        {"required": ["missing"]}, {"$ref": "https://untrusted.invalid/schema"},
        {"$ref": "#/components/schemas/Version"},
    ):
        mutated = copy.deepcopy(source)
        mutated["components"]["schemas"]["Version"].update(constraint)
        rejected(lambda: render(mutated))
    cycle = {"components": {"schemas": {"Loop": {"$ref": "#/components/schemas/Loop"}}}}
    rejected(lambda: expanded_example(cycle["components"]["schemas"]["Loop"], cycle))
    rejected(lambda: expanded_example({"$ref": "https://untrusted.invalid/schema"}, {}))
    mutated = copy.deepcopy(source)
    mutated["paths"][PATHS["list_crates"]]["get"]["operationId"] = "../other"
    rejected(lambda: render(mutated))
    del mutated["paths"][PATHS["list_crates"]]
    rejected(lambda: render(mutated))
    assert {p.name for p in (OUTPUT / "fixtures").glob("*.json")} == set(fixtures)
    print("7 catalog schema and fixture regression groups passed.")


def enum_examples():
    branch = {"type": "object", "required": ["provider"], "properties": {
        "provider": {"type": "string", "enum": ["github", "gitlab"]}}}
    assert expanded_example({"oneOf": [branch, {"type": "null"}]}, {}) == {
        "provider": "github"}
    assert expanded_example({"oneOf": [{"type": "null"}, branch]}, {}) is None
    for choices in ([], None, "github", [1]):
        rejected(lambda: expanded_example({"type": "string", "enum": choices}, {}))


def one_of_constraints():
    for sibling in ({"type": "string"}, {"enum": ["x"]}, {"format": "date-time"}):
        source = document()
        source["components"]["schemas"]["Version"]["properties"]["num"] = {
            "oneOf": [{"type": "integer"}], "example": "1.0.0", **sibling}
        try:
            render(source)
        except ValueError as error:
            assert "oneOf sibling constraint" in str(error), error
        else:
            raise AssertionError("oneOf sibling constraint silently ignored")
    for choices in ([], None, {}, "string", [{"type": "integer"}] * 9):
        source = document()
        source["components"]["schemas"]["Version"]["properties"]["num"] = {
            "oneOf": choices, "example": "1.0.0"}
        try:
            render(source)
        except ValueError as error:
            assert "oneOf branch count" in str(error), error
        else:
            raise AssertionError("invalid oneOf branches accepted")
    for count in (1, 8):
        source = document()
        source["components"]["schemas"]["Version"]["properties"]["num"] = {
            "oneOf": [{"type": "string"}] * count, "example": "1.0.0",
            "description": "annotation", "deprecated": False}
        table, _ = render(source)
        assert "Node::OneOf" in table


if __name__ == "__main__":
    main()
