"""Static, bounded reading of the pinned generated Scaleway async SDK. No imports of SDK code."""

from __future__ import annotations

import ast
from dataclasses import dataclass
import re
import warnings

from scaleway_clients import MAX_FILE, PINS, read_source
from scaleway_sdk_surface import key, require
from scaleway_source_fetch import InventoryError

PYTHON = "50a9355af28be8ff96c49e2db36ecbe334da2436"
ROOT = "scaleway-async/scaleway_async/"
MAX_NODES = 32000


def parse(text: str) -> ast.Module:
    """Parse only bounded, hash-checked inputs and cap the AST before visiting functions."""
    require(isinstance(text, str) and 0 < len(text.encode("utf-8")) <= MAX_FILE, "Python file out of bounds")
    try:
        # Some pinned docstrings contain backslash-brace escapes, not Python code.
        with warnings.catch_warnings():
            warnings.filterwarnings("ignore", message=r"invalid escape sequence", category=SyntaxWarning)
            warnings.filterwarnings("ignore", message=r"invalid escape sequence", category=DeprecationWarning)
            tree = ast.parse(text, mode="exec")
    except (SyntaxError, ValueError, RecursionError):
        raise InventoryError("invalid pinned Python source") from None
    pending, count = [(tree, 0)], 0
    while pending:
        node, depth = pending.pop()
        count += 1
        require(count <= MAX_NODES and depth <= 48, "Python AST exceeds review limits")
        pending.extend((child, depth + 1) for child in ast.iter_child_nodes(node))
    return tree


def constant(node: ast.AST) -> str:
    require(isinstance(node, ast.Constant) and isinstance(node.value, str), "non-literal SDK key")
    return node.value


def annotation(node: ast.AST) -> str:
    """Closed type grammar. In particular, never evaluate annotations or defaults."""
    if isinstance(node, ast.Name):
        return node.id
    if isinstance(node, ast.Constant) and node.value is None:
        return "None"
    if isinstance(node, ast.Subscript) and isinstance(node.value, ast.Name):
        kind = node.value.id
        if kind in {"list", "Optional"}:
            return f"{kind}[{annotation(node.slice)}]"
        if kind == "dict" and isinstance(node.slice, ast.Tuple) and len(node.slice.elts) == 2:
            k, v = node.slice.elts
            require(annotation(k) == "str", "unsupported map key")
            return f"dict[str, {annotation(v)}]"
    raise InventoryError("unsupported Python wire annotation")


def simple(name: str) -> str:
    """Bridge case-only differences such as API/Api and IPs/Ips."""
    return name.replace("_", "").lower()


def is_name(expr: ast.AST, name: str) -> bool:
    return isinstance(expr, ast.Name) and expr.id == name


def attr(expr: ast.AST, base: str, member: str) -> bool:
    return isinstance(expr, ast.Attribute) and is_name(expr.value, base) and expr.attr == member


def path_template(node: ast.AST) -> str:
    if isinstance(node, ast.Constant):
        return constant(node)
    require(isinstance(node, ast.JoinedStr), "not a static URL template")
    result = ""
    for term in node.values:
        if isinstance(term, ast.FormattedValue):
            require(isinstance(term.value, ast.Name) and re.fullmatch("param_[a-z0-9_]+", term.value.id)
                    and term.conversion == -1 and term.format_spec is None, "unsupported Python path binding")
            result += "{" + term.value.id[6:] + "}"
        else:
            literal = constant(term)
            require("{" not in literal and "}" not in literal, "literal path braces")
            result += literal
    return result


def argument(node: ast.AST, wire: str) -> None:
    if isinstance(node, ast.BoolOp) and isinstance(node.op, ast.Or):
        require(len(node.values) == 2, "unexpected fallback")
        node, default = node.values
        require(isinstance(default, ast.Attribute) and attr(default.value, "self", "client")
                and default.attr == "default_" + wire, "unexpected Python client default")
    require(isinstance(node, ast.Name) and node.id.rstrip("_") == wire, "wire argument alias mismatch")


def choices(call: ast.Call, *, query: bool) -> list[str]:
    require(isinstance(call, ast.Call) and is_name(call.func, "resolve_one_of") and len(call.args) == 1
            and isinstance(call.args[0], ast.List), "unsupported choice expression")
    keys = []
    for arg in call.args[0].elts:
        require(isinstance(arg, ast.Call) and is_name(arg.func, "OneOfPossibility"), "missing SDK choice")
        if query:
            require(len(arg.args) == 2, "unexpected query choice")
            name = constant(arg.args[0])
            argument(arg.args[1], name)
        else:
            args = {k.arg: k.value for k in arg.keywords}
            name = constant(args["param"])
            require(attr(args["value"], "request", name), "unexpected request choice")
        require(name not in keys, "duplicate Python choice")
        keys.append(name)
    require(keys, "empty Python choice")
    return keys


def query_fields(expression: ast.AST) -> tuple[set, list]:
    require(isinstance(expression, ast.Dict), "unknown SDK query")
    names, groups = [], []
    for name, value in zip(expression.keys, expression.values):
        if name is None:
            groups.append(choices(value, query=True))
            names.extend(groups[-1])
        else:
            wire = constant(name)
            argument(value, wire)
            names.append(wire)
    require(len(set(names)) == len(names), "duplicate query key")
    return set(names), groups


def body_class(expression: ast.AST, arguments: set) -> str:
    if isinstance(expression, ast.Dict):
        require(not expression.keys, "unknown literal body")
        return "{}"
    require(isinstance(expression, ast.Call) and len(expression.args) == 2 and not expression.keywords
            and attr(expression.args[1], "self", "client"), "unsupported Python body")
    init = expression.args[0]
    require(isinstance(init, ast.Call) and isinstance(init.func, ast.Name) and not init.args
            and is_name(expression.func, "marshal_" + init.func.id), "unsupported SDK serializer")
    require(len(init.keywords) == len(arguments) and {k.arg for k in init.keywords} == arguments
            and all(is_name(k.value, k.arg) for k in init.keywords), "incomplete body arguments")
    return init.func.id


@dataclass
class Call:
    """The Python side of a generated HTTP operation, before any Go reconciliation."""

    method: str
    path: str
    receiver: str
    function: ast.AsyncFunctionDef
    request: ast.Call

    def bindings(self) -> tuple[dict, set, list, str | None, str]:
        fn, node = self.function, self.request
        require(len(fn.args.args) == 1 and fn.args.args[0].arg == "self" and not fn.args.posonlyargs
                and not fn.args.vararg and not fn.args.kwarg, "unknown method signature")
        args, names = {}, set()
        for arg, default in zip(fn.args.kwonlyargs, fn.args.kw_defaults, strict=True):
            wire = arg.arg.rstrip("_")
            require(wire not in args and (default is None or isinstance(default, ast.Constant)
                                          and default.value is None), "invalid parameter or default")
            args[wire] = (annotation(arg.annotation), default is None)
            names.add(arg.arg)
        path_vars = set()
        for statement in fn.body:
            if isinstance(statement, ast.Assign) and isinstance(statement.value, ast.Call):
                call = statement.value
                if is_name(call.func, "validate_path_param"):
                    require(len(call.args) == 2 and len(statement.targets) == 1, "unexpected path validator")
                    wire = constant(call.args[0])
                    require(is_name(statement.targets[0], "param_" + wire) and wire not in path_vars,
                            "renamed or duplicate path argument")
                    argument(call.args[1], wire)
                    path_vars.add(wire)
        require(path_vars == set(re.findall(r"{(\w+)}", self.path)) and path_vars <= args.keys(),
                "Python path fields unaccounted for")
        query, groups, body = set(), [], None
        require(len(node.keywords) <= 1, "unreviewed Python request flags")
        for keyword in node.keywords:
            if keyword.arg == "params":
                query, groups = query_fields(keyword.value)
            elif keyword.arg == "body":
                body = body_class(keyword.value, names)
            else:
                raise InventoryError("unrecognized Python argument location")
        if body in (None, "{}"):
            require(path_vars | query == args.keys() and not path_vars & query, "missing Python arguments")
        model = annotation(fn.returns)
        returns = [node for node in ast.walk(fn) if isinstance(node, ast.Return)]
        if model == "None":
            require(not returns, "unexpected return data")
        else:
            require(len(returns) == 1, "ambiguous Python return")
            output = returns[0].value
            require(isinstance(output, ast.Call) and is_name(output.func, "unmarshal_" + model)
                    and len(output.args) == 1 and isinstance(output.args[0], ast.Call)
                    and attr(output.args[0].func, "res", "json"), "unsupported response decoding")
        return args, query, groups, body, model


def calls(tree: ast.Module) -> dict:
    """Index literal HTTP requests, without mistaking pagination or waiters for routes."""
    result = {}
    for cls in tree.body:
        if not isinstance(cls, ast.ClassDef):
            continue
        for fn in cls.body:
            if not isinstance(fn, ast.AsyncFunctionDef):
                continue
            for node in ast.walk(fn):
                if not isinstance(node, ast.Call) or not attr(node.func, "self", "_request"):
                    continue
                require(len(node.args) == 2, "unexpected positional HTTP arguments")
                method, path = constant(node.args[0]), path_template(node.args[1])
                wire = key(dict(method=method, path=path))
                require(method in {"GET", "POST", "PUT", "DELETE", "PATCH"} and wire not in result,
                        "duplicate or unknown Python method")
                result[wire] = Call(method, path, cls.name, fn, node)
    require(result and len(result) == sum(isinstance(n, ast.Call) and attr(n.func, "self", "_request")
                                          for n in ast.walk(tree)), "incomplete Python route index")
    return result


def fields(cls: ast.ClassDef) -> dict:
    result = {}
    for node in cls.body:
        if not isinstance(node, ast.AnnAssign):
            continue
        require(isinstance(node.target, ast.Name), "non-field declaration")
        name = node.target.id.rstrip("_")
        require(name not in result, "duplicate wire field in " + cls.name)
        result[name] = annotation(node.annotation)
    return result


def marshal_keys(fn: ast.FunctionDef) -> tuple[set, list]:
    """Collect actual JSON writes, distinguishing defaults and grouped one-of writes."""
    names, groups = [], []
    for node in ast.walk(fn):
        if isinstance(node, ast.Call) and is_name(node.func, "resolve_one_of"):
            groups.append(choices(node, query=False))
            names.extend(groups[-1])
        elif isinstance(node, ast.Assign):
            target = node.targets[0]
            require(len(node.targets) == 1 and isinstance(target, ast.Subscript)
                    and is_name(target.value, "output"), "unknown marshaller assignment")
            name = constant(target.slice)
            if isinstance(node.value, ast.Attribute) and is_name(node.value.value, "defaults"):
                require(node.value.attr == "default_" + name, "unexpected SDK body default")
                continue
            values = [v.attr.rstrip("_") for v in ast.walk(node.value)
                      if isinstance(v, ast.Attribute) and is_name(v.value, "request")]
            require(values == [name], "marshaller field alias mismatch: " + name)
            names.append(name)
    require(len(names) == len(set(names)), "duplicate marshaller key")
    return set(names), groups


def unmarshal_keys(fn: ast.FunctionDef) -> set:
    names, assigned = [], set()
    for node in ast.walk(fn):
        if isinstance(node, ast.Call) and attr(node.func, "data", "get"):
            require(node.args, "missing response key")
            names.append(constant(node.args[0]))
        if isinstance(node, ast.Subscript) and isinstance(node.ctx, ast.Store) and is_name(node.value, "args"):
            assigned.add(constant(node.slice).rstrip("_"))
    require(len(names) == len(set(names)) and set(names) == assigned, "response field alias mismatch")
    return assigned


class Client:
    """Hold only one Python package's AST at a time."""

    def __init__(self, package: str) -> None:
        require(PINS["python"][0] == PYTHON and re.fullmatch(r"[a-z0-9_]+/v[a-z0-9]+", package),
                "unreviewed Python source")
        directory = ROOT + package + "/"
        self.calls = calls(parse(read_source(directory + "api.py")))
        self.models, self.codecs = {}, {}
        for item in parse(read_source(directory + "types.py")).body:
            if isinstance(item, ast.ClassDef):
                name = simple(item.name)
                require(name not in self.models, "ambiguous Python model: " + item.name)
                self.models[name] = item
        for item in parse(read_source(directory + "marshalling.py")).body:
            if isinstance(item, ast.FunctionDef):
                require(item.name not in self.codecs, "duplicate Python marshaller")
                self.codecs[item.name] = item

    def model(self, name: str) -> ast.ClassDef:
        require(simple(name) in self.models, "missing Python model: " + name)
        return self.models[simple(name)]

    def enum(self, name: str) -> list:
        return [constant(node.value) for node in self.model(name).body if isinstance(node, ast.Assign)]

    def verify(self, name: str, keys: set, groups: list, *, request: bool) -> None:
        prefix = "marshal_" if request else "unmarshal_"
        function = prefix + self.model(name).name
        require(function in self.codecs, "missing Python codec: " + function)
        codec = self.codecs[function]
        if request:
            observed, one_of = marshal_keys(codec)
            require(one_of == groups, "one-of mismatch: " + name)
        else:
            observed = unmarshal_keys(codec)
        require(observed == keys, "wire keys disagree with Python codec: " + name)
