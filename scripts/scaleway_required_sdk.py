"""Static evidence for the Scaleway body review; never execute generated SDK code."""

from __future__ import annotations

import ast
from functools import lru_cache
import io
from pathlib import Path
import re
import tarfile

from provider_drift_model import read_bounded_bytes
import scaleway_clients as clients
from scaleway_compatibility import require
from scaleway_control_wire import body_groups
import scaleway_sdk_ast as py
import scaleway_sdk_surface as go
from scaleway_sdk_wire import Models, structure


# No generated request at the exact catalog method/path in the three clients.
NO_SDK = {
    "generative_apis/v1/Api/ListConsumptionLimits",
    "generative_apis/v1/Api/SetConsumptionLimits",
    "iam/v1alpha1/Api/CheckPermissions",
    "inference/v1/Api/GetModelEula",
    "inference/v1/Api/VerifyModel",
    "instance/v1/Api/GetServerUserData",
    "instance/v1/Api/SetServerUserData",
    "instance/v1/Api/SetVolume",
    "marketplace/v2/ConsoleApi/ListFullImages",
    "mnq/v1beta1/ConsoleApi/GetProtocols",
}
GO_ONLY = "vpc/v2/RoutesWithNexthopApi/ListRoutesWithNexthop"
# The TS client has /move-ipam, not the catalog's /move-regional-ipam-ip.
NO_TS = "lb/v1/ZonedApi/MoveRegionalIpamIP"
PRIVATE = {"_SetSecurityGroupRequest", "_SetSecurityGroupRuleRequest", "_SetSnapshotRequest"}
PROFILE = {"organization", "organization_id", "project", "project_id", "region", "zone"}


def _assign(node: ast.AST, wire: str) -> ast.AST:
    require(isinstance(node, ast.Assign) and len(node.targets) == 1, "unexpected marshal assignment")
    dst = node.targets[0]
    require(isinstance(dst, ast.Subscript) and py.is_name(dst.value, "output")
            and py.constant(dst.slice) == wire, "unexpected marshal destination")
    return node.value


def _writes(fn: ast.FunctionDef) -> tuple[set, set, set]:
    """Distinguish a conditional JSON write, profile fallback and resolve_one_of."""
    outputs, defaults, groups = [], set(), set()
    for stmt in fn.body:
        if isinstance(stmt, ast.Expr):
            call = stmt.value
            require(isinstance(call, ast.Call) and py.attr(call.func, "output", "update")
                    and len(call.args) == 1 and not call.keywords, "unexpected serializer expression")
            choice = py.choices(call.args[0], query=False)
            groups.add(frozenset(choice))
            outputs.extend(choice)
        elif isinstance(stmt, ast.If):
            test = stmt.test
            require(isinstance(test, ast.Compare) and isinstance(test.left, ast.Attribute)
                    and py.is_name(test.left.value, "request") and len(test.ops) == 1
                    and isinstance(test.ops[0], ast.IsNot) and isinstance(test.comparators[0], ast.Constant)
                    and test.comparators[0].value is None and len(stmt.body) == 1,
                    "unknown serializer condition")
            name = test.left.attr.rstrip("_")
            value = _assign(stmt.body[0], name)
            uses = [v.attr.rstrip("_") for v in ast.walk(value)
                    if isinstance(v, ast.Attribute) and py.is_name(v.value, "request")]
            require(uses == [name], "marshaller field mismatch")
            outputs.append(name)
            if stmt.orelse:
                fallback = name + "_id" if name in {"project", "organization"} else name
                require(name in PROFILE and len(stmt.orelse) == 1 and
                        py.attr(_assign(stmt.orelse[0], name), "defaults", "default_" + fallback),
                        "unexpected profile substitution")
                defaults.add(name)
        else:
            require(isinstance(stmt, (ast.AnnAssign, ast.Return)), "unreviewed serializer statement")
    require(len(outputs) == len(set(outputs)), "duplicate emitted field")
    return set(outputs), defaults, groups


def _generated(expr: ast.AST, name: str) -> str:
    """Only one non-verbatim keyword pattern occurs: name or random_name(prefix=...)."""
    require(name == "name" and isinstance(expr, ast.BoolOp) and isinstance(expr.op, ast.Or)
            and len(expr.values) == 2 and py.is_name(expr.values[0], name), "unexpected body argument")
    call = expr.values[1]
    require(isinstance(call, ast.Call) and py.is_name(call.func, "random_name") and not call.args
            and len(call.keywords) == 1 and call.keywords[0].arg == "prefix", "unexpected name fallback")
    prefix = py.constant(call.keywords[0].value)
    require(re.fullmatch(r"[a-zA-Z0-9_]{1,32}", prefix), "unknown generated prefix")
    return prefix


def _python(client: py.Client, route: tuple, go_model: str) -> tuple[dict, set]:
    """Correlate method argument, request constructor, model and marshaller by wire key."""
    call = client.calls[route]
    args = call.function.args
    require(len(args.args) == 1 and args.args[0].arg == "self" and not args.posonlyargs
            and not args.vararg and not args.kwarg, "unreviewed Python call")
    params = {}
    for arg, default in zip(args.kwonlyargs, args.kw_defaults, strict=True):
        name = arg.arg.rstrip("_")
        ann = py.annotation(arg.annotation)
        required = default is None
        require(name not in params and (required or isinstance(default, ast.Constant)
                and default.value is None) and required != ann.startswith("Optional["),
                "unreviewed SDK argument or default")
        params[name] = dict(python_required=required, python_type=ann)
    require(len(call.request.keywords) == 1 and call.request.keywords[0].arg == "body",
            "expected one SDK body")
    marshal = call.request.keywords[0].value
    require(isinstance(marshal, ast.Call) and len(marshal.args) == 2 and not marshal.keywords
            and py.attr(marshal.args[1], "self", "client"), "unreviewed request serializer")
    init = marshal.args[0]
    require(isinstance(init, ast.Call) and isinstance(init.func, ast.Name) and not init.args
            and py.simple(init.func.id) == py.simple(go_model)
            and py.is_name(marshal.func, "marshal_" + init.func.id), "SDK request model divergence")
    forwarded, generated = set(), {}
    for item in init.keywords:
        require(item.arg is not None, "unreviewed spread arguments")
        wire = item.arg.rstrip("_")
        require(wire not in forwarded, "duplicate forwarded argument")
        forwarded.add(wire)
        if not py.is_name(item.value, item.arg):
            generated[wire] = _generated(item.value, item.arg)
    require(forwarded == params.keys(), "missing or extra SDK constructor arguments")
    writes, defaults, groups = _writes(client.codecs["marshal_" + init.func.id])
    require(writes <= forwarded and generated.keys() <= writes, "unbound SDK body field")
    # Three protected Instance PUT helpers import non-archived private models.
    # Their public-route review cannot rely on private model annotations.
    private = init.func.id in PRIVATE
    if not private:
        model = client.model(init.func.id)
        annotations = py.fields(model)
        initialized = {v.target.id.rstrip("_") for v in model.body if isinstance(v, ast.AnnAssign)
                       and v.value is not None}
    result = {}
    for name in sorted(writes):
        field = params[name]
        if not private:
            require(annotations[name] == field["python_type"] and
                    (name in initialized) != field["python_required"], "signature/model disagreement")
        result[name] = field | {"profile": name in defaults, "generated": generated.get(name),
                                "private": private, "choice": any(name in g for g in groups)}
    return result, groups


def _ts_requests(package: str) -> dict:
    """Index the checked-in TS apis by method and complete route, not a model alias."""
    path = "packages_generated/" + package.replace("/", "/src/") + "/api.gen.ts"
    text = clients.read_source(path)
    routes = clients.routes(text, "js")
    previous, out = 0, {}
    for match in re.finditer(r"method: '[A-Z]+',\s*path: `/[^`\n]{0,2048}`,", text):
        route = next(iter(clients.routes(match[0], "js")))
        prefix = text[previous:match.start()]
        previous = match.end()
        models = re.findall(r"\bmarshal(\w+)\(\s*request,\s*this\.client\.settings", prefix)
        require(route not in out and len(models) <= 1, "ambiguous TS route")
        out[route] = models[0] if models else None
    require(out.keys() == routes, "incomplete TS method index")
    return out


def _ts_fields(text: str) -> dict:
    """Read only flat generated request property names and optional markers."""
    # Examples in comments can contain a line beginning with a closing brace.
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    models = {}
    for model, clause in re.findall(r"^export (?:type|interface) (\w+)(?: =)? \{(.*?)^\}", text, re.M | re.S):
        if not model.endswith("Request"):
            continue
        require(model not in models, "duplicate TS request")
        fields = {}
        for name, optional in re.findall(r"^  (\w+)(\??): ", clause, re.M):
            key = py.simple(name)
            require(key not in fields, "ambiguous TS property")
            fields[key] = not optional
        models[model] = fields
    return models


def typescript(path: Path) -> dict:
    """Optional independent replay of the exact, local, pinned TS types archive."""
    raw = read_bounded_bytes(path, "TypeScript archive", clients.MAX_COMPRESSED)
    revision, sha = clients.PINS["js"]
    require(clients.digest(raw) == sha, "unreviewed TypeScript archive")
    prefix = f"scaleway-sdk-js-{revision}/"
    pattern = r"packages_generated/([a-z0-9_-]+)/src/(v[a-z0-9]+)/types(?:\.private)?\.gen\.ts"
    result, seen = {}, set()
    with tarfile.open(fileobj=io.BytesIO(raw), mode="r|gz") as archive:
        for index, member in enumerate(archive):
            require(index < 12000, "excessive archive membership")
            match = re.fullmatch(pattern, member.name.removeprefix(prefix))
            if not match:
                continue
            require(member.name.startswith(prefix) and member.name not in seen and member.isfile()
                    and 0 < member.size <= clients.MAX_FILE, "unreviewed TS member")
            seen.add(member.name)
            with archive.extractfile(member) as source:
                data = source.read(clients.MAX_FILE + 1)
            require(len(data) == member.size, "truncated TS source")
            models = result.setdefault("/".join(match.groups()), {})
            fresh = _ts_fields(data.decode("utf-8"))
            require(models.keys().isdisjoint(fresh), "duplicate public/private request")
            models.update(fresh)
    require(len(seen) == 64, "TypeScript source membership changed")
    return result


class Evidence:
    """Bounded, offline replay of corroborating code. No request construction."""

    def __init__(self, control: dict, archive: Path | None = None):
        self.types = typescript(archive) if archive is not None else None
        self.routes = clients.read_routes()
        self.files, _ = go.sources(control, go.DIRECTORY, go.SDK)
        self.index = {}
        for file, text in self.files.items():
            for route, request in go.requests(text):
                address = go.key(route)
                require(address not in self.index, "ambiguous Go request")
                self.index[address] = file, request
        self.package = lru_cache(maxsize=3)(self._load)

    def _load(self, file: str) -> tuple:
        package = "/".join(file.split("/")[1:3])
        client = py.Client(package)
        # Empty Go comment lines separate paragraphs inside field comments.
        text = re.sub(r"^\t//$", "", self.files[file], flags=re.M)
        return package, client, Models(package, text, client), _ts_requests(package)

    def inspect(self, key: str, row: dict, node: dict) -> dict:
        """Check body presence on all routes, and collect nonempty JSON wire fields."""
        route = go.key(row)
        if key in NO_SDK:
            require(route not in self.index and all(route not in r for r in self.routes.values()),
                    f"previously catalog-only operation now in SDK: {key}")
            return {"fields": {}}
        if key == GO_ONLY:
            require(not node and route in self.index and ".SetBody(" not in self.index[route][1]
                    and all(route not in r for r in self.routes.values()), "changed VPC list route")
            return {"fields": {}}
        require(route in self.index and route in self.routes["python"], f"missing SDK method: {key}")
        file, request = self.index[route]
        package, client, models, ts = self.package(file)
        if not node.get("properties"):
            bodies = [kw.value for kw in client.calls[route].request.keywords if kw.arg == "body"]
            require(route in ts and ts[route] is None, f"unexpected TS body: {key}")
            if not node:
                require(not bodies and ".SetBody(" not in request, f"unexpected JSON body: {key}")
                return {"fields": {}}
            require(len(bodies) == 1 and isinstance(bodies[0], ast.Dict)
                    and not bodies[0].keys, f"unexpected Python body: {key}")
        match = re.search(r"\(req \*(\w+)", request.splitlines()[0])
        require(match and request.count(".SetBody(req)") == 1, f"unreviewed Go body: {key}")
        model = match[1]
        shape = structure(models.structs[model])
        go_fields = {f.tag: f for f in shape.fields.values() if f.tag != "-"}
        if not node.get("properties"):
            require(not go_fields, f"unexpected Go fields: {key}")
            return {"fields": {}}
        go_groups = {frozenset(shape.fields[f].tag for f in group) for group in shape.groups}
        fields, groups = _python(client, route, model)
        require(len(go_fields) == sum(f.tag != "-" for f in shape.fields.values())
                and go_fields.keys() == fields.keys() and groups == go_groups, f"SDK disagreement: {key}")
        props = node["properties"].keys()
        visible = {frozenset(group & props) for group in groups if group & props}
        schema_groups = {frozenset(group) for gs in body_groups(node).values() for group in gs}
        require(visible == schema_groups and props <= fields.keys(), f"SDK/schema disagreement: {key}")
        ts_model = ts.get(route)
        if key == NO_TS:
            require(route not in self.routes["js"], "unreviewed TS LB move route")
        else:
            require(ts_model and py.simple(ts_model) == py.simple(model), f"TS model disagreement: {key}")
        for name, evidence in fields.items():
            g = go_fields[name]
            values = re.findall(r"\breq\." + g.name + r" = ([^\n]+)", request)
            require(len(values) <= 1, f"ambiguous Go fallback: {key}.{name}")
            prefix = evidence["generated"]
            if prefix:
                require(values == [f'namegenerator.GetRandomName("{prefix}")'],
                        f"name-generator divergence: {key}")
            elif values:
                require(name in PROFILE and values[0].lstrip("&") == "default" + g.name
                        and (evidence["profile"] or evidence["choice"] or
                             (key, name) == ("s2s_vpn/v1alpha1/Api/CreateVpnGateway", "zone")),
                        f"unreviewed Go fallback: {key}.{name}")
            else:
                require(not evidence["profile"], f"Go profile fallback missing: {key}.{name}")
            require(not (evidence["python_required"] and (values or evidence["choice"])),
                    f"required SDK field with fallback or choice: {key}.{name}")
            if self.types is not None and ts_model:
                optionality = self.types[package][ts_model]
                require(optionality.get(py.simple(name)) is evidence["python_required"],
                        f"TS requiredness differs: {key}.{name}")
            evidence.update(go_type=g.kind, omit_empty=g.omit,
                            go_default=values[0] if values else None)
        return dict(package=package, go_file=file, go_model=model,
                    python_method=client.calls[route].function.name, ts_model=ts_model, fields=fields)
