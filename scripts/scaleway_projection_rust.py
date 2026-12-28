"""Independent, non-executable Rust declaration witnesses for the control projection.

The generated API is macro data. Compare its parsed arguments with logical
model facts; never grep Rust, count lines, execute generated code or import
the emitter's descriptor, tag, rule, operation or page implementations.
"""
from __future__ import annotations

import json
from pathlib import Path, PurePosixPath
import subprocess

from scaleway_catalog.patterns import filename
from scaleway_catalog.project import Call
from scaleway_catalog.schema import Model, Type, pascal, snake
from scaleway_compatibility import require
from scaleway_inventory import ROOT

# The Rust DataType tag and the wire Rule are different. Several distinct wire
# formats intentionally share the same borrowed input and checked output type.
TAGS = {
    "Boolean": "bool", "I32": "i32", "I64": "i64", "U32": "u32", "U64": "u64",
    "F32": "f32", "F64": "sdk::Decimal", "Csv": "sdk::Array<sdk::Text>",
    "Base64": "sdk::Bytes", "Binary": "sdk::Bytes", "Point": "sdk::Point",
    "Structured": "sdk::Structured",
    **dict.fromkeys(("String", "Srn", "Uuid", "Ip", "Cidr", "Timestamp", "Duration",
                     "UuidOrDetach"), "sdk::Text"),
}
CHECK = "scaleway-projections"
MANIFEST = ROOT / "tools/prepared-coverage-check/Cargo.toml"


def tool() -> Path:
    build = subprocess.run(
        ["cargo", "build", "--locked", "--offline", "--quiet", "--manifest-path", str(MANIFEST),
         "--bin", CHECK, "--message-format=json-render-diagnostics"],
        check=True, stdout=subprocess.PIPE, timeout=300, cwd=ROOT)
    path, = [Path(row["executable"]) for row in map(json.loads, build.stdout.splitlines())
             if row.get("executable") and row["target"]["name"] == CHECK]
    return path


def compare(binary: Path, label: str, witness: str, rust: bytes, *, mode="") -> None:
    data = witness.encode("ascii") + b"\0" + rust
    require(len(data) <= 16 * 1024 * 1024 and data.count(b"\0") == 1, f"{label}: invalid module")
    command = [str(binary)] + (["--" + mode] if mode else [])
    check = subprocess.run(command, input=data, stderr=subprocess.PIPE, timeout=30, cwd=ROOT)
    require(check.returncode == 0, f"{label}: {check.stderr[:512].decode('utf-8', 'replace').strip()}")


def tag(t: Type) -> str:
    if t.kind == "Object":
        return f"sdk::Object<super::{t.nested}>"
    if t.kind in ("List", "Map"):
        inner = tag(t.nested)
        if t.nested.optional:
            inner = f"sdk::Item<{inner}>"
        container = "Array" if t.kind == "List" else "Dictionary"
        return f"sdk::{container}<{inner}>"
    return TAGS[t.kind]


def rule(t: Type) -> str:
    kind = t.kind
    if kind == "Object":
        kind += f"(<super::{t.nested} as sdk::schema::Sealed>::definition)"
    elif kind in ("List", "Map"):
        kind += f"(&{rule(t.nested)})"
    base = f"sdk::Rule::new(sdk::schema::Kind::{kind})"
    controls = []
    if t.pattern is not None:
        controls.append(f'pattern: Some(include_bytes!("../../../{filename(t.pattern)}"))')
    if t.choices:
        controls.append("choices: &" + json.dumps(t.choices))
    if t.optional:
        controls.append("nullable: true")
    if t.minimum is not None:
        controls.append(f"lower: Some({t.minimum})")
    if t.maximum is not None:
        controls.append(f"upper: Some({t.maximum})")
    if not controls:
        return base
    return "sdk::Rule {" + ", ".join(controls) + ", .." + base + "}"


def groups(rows: list) -> str:
    return "&[" + ",".join("&" + json.dumps(names) for names in rows) + "]"


def model(m: Model) -> str:
    lines = [f'sdk::define::model!{{{m.name}, "", {groups(m.mandatory)}, {groups(m.groups)}, '
             f'{json.dumps(m.money)};']
    args = []
    for field in m.fields:
        typ = tag(field.kind)
        lines.append(f'{field.prop}: {typ} = ({json.dumps(field.name)}, {field.where}, '
                     f'{json.dumps(field.required)}, {rule(field.kind)}, "");')
        if field.required:
            args.append(f"{field.prop.lower()}: {typ} = {field.prop}")
    lines.append("}")
    if m.builder:
        fields = f", {m.name}Fields" if len(args) > 7 else ""
        lines.append(f"sdk::define::constructor!{{{m.name}, {m.builder}{fields}; {', '.join(args)}}}")
    return "\n".join(lines)


def page(progress: dict) -> str:
    if "style" not in progress:
        return "None"
    return (f'Some(sdk::schema::Pages {{ style: sdk::schema::Paging::{progress["style"]}, '
            f'maximum: {progress["maximum"]}, name: {json.dumps(progress["field"])}, '
            f'kind: sdk::schema::Collection::{progress["kind"]}, '
            f'total: sdk::schema::Total::{progress["total"]} }})')


def operation(c: Call) -> str:
    w = c.wire
    service, version = w["path"].split("/")[1:3]
    version = version.capitalize().replace("beta", "Beta").replace("alpha", "Alpha")
    places = "crate::identity::LocalityPolicy::Global"
    if w["locality"] != "global":
        axis = w["locality"].title()
        items = ", ".join(f"crate::identity::{axis}::{pascal(place)}" for place in c.places)
        places = f"crate::identity::LocalityPolicy::{axis}s(&[{items}])"
    return f"""sdk::define::operation! {{ {c.model.name} => super::{c.output}, sdk::schema::Spec {{
        key: {json.dumps(w['id'])}, owner: {w['owner']}, operation: cloud_sdk::operation_id!("{snake(w['id'])}"),
        service: cloud_sdk::service_id!({json.dumps(service)}), version: sdk::ApiVersion::{version},
        locations: {places},
        method: sdk::Method::{w['method'].title()}, template: {json.dumps(w['path'])},
        body: sdk::schema::Body::{c.body}, reply: sdk::schema::Reply::{c.reply},
        pages: {page(w['progress'])},
        risk: sdk::Risk::{c.risk['risk']}, precondition: {json.dumps(c.risk['precondition'])},
        sensitive_read: {json.dumps(c.risk['sensitive_read'])},
        experimental: {json.dumps(w.get('stability') == 'experimental')},
        deprecated: {json.dumps(w['deprecated'])},
    }} }}"""


def verify(projects: dict, files: dict[str, bytes]) -> None:
    """Check all interface parts and their public paths; patterns also use exact regeneration."""
    binary = tool()
    bindings = {}
    parts = {PurePosixPath(*path): [] for path in projects}
    auxiliary = {}
    for name, content in files.items():
        file = PurePosixPath(name)
        if file.suffix != ".rs":
            continue
        if file.parent in parts and file.stem.startswith("part_"):
            parts[file.parent].append(content)
            bindings.setdefault(file.parent, set()).add(f"mod {file.stem}; pub use {file.stem}::*;")
        else:
            auxiliary[name] = content
    for path, block in sorted(projects.items()):
        root = PurePosixPath()
        for segment in path:
            bindings.setdefault(root, set()).add(f"pub mod {segment};")
            root /= segment
        require(parts[root], f"missing emitted interface: {root}")
        evidence = [model(m) for m in block.models.values()]
        evidence.extend(operation(call) for call in block.calls)
        compare(binary, str(root), "\n".join(evidence), b"\n".join(parts[root]))
    for parent, required in sorted(bindings.items()):
        label = str(parent / "mod.rs")
        require(label in auxiliary, f"missing module {label}")
        compare(binary, label, "\n".join(sorted(required)), auxiliary.pop(label), mode="exports")
    for label, content in auxiliary.items():
        compare(binary, label, "", content, mode="auxiliary")
