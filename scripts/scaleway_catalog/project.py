"""Connect the offline correlation ledger to typed control operations."""
from __future__ import annotations

from dataclasses import dataclass

from check_scaleway_routes import locations
from scaleway_compatibility import require
from scaleway_ownership import operation_key
from scaleway_pagination import deref
from scaleway_control_wire import file_modes, query_plan
from scaleway_required import required_fields

from .decisions import REQUIRED
from .schema import Model, Property, Type, Types, snake, unwrap


@dataclass
class Call:
    model: Model
    output: str
    wire: dict
    risk: dict
    places: list[str]
    body: str
    reply: str


def module(entry: dict) -> tuple[str,...]:
    interface = entry["interface"].removesuffix("Api")
    return (entry["family"],entry["version"],snake(interface or "api"))


def body_type(schema: dict, body: dict) -> tuple[str | None,dict]:
    content = deref(schema,body).get("content",{})
    require(len(content)<=1,"unreviewed media variants")
    if not content:
        return None, {}
    media, = content
    require(media in {"application/json","*/*"}, "unreviewed representation " + media)
    return media, content[media]["schema"]


class Projection(Types):
    def __init__(self, rows: list):
        super().__init__({o["operation_id"] for _,_,o,_ in rows})
        self.calls: list[Call] = []
        for e,s,o,wire in rows:
            self.operation(e,s,o,wire)

    def inputs(self, schema: dict, key: str, template: str, method: str, op: dict,
               presence: frozenset[str] = frozenset()) -> tuple[Model,str]:
        name = op["operationId"]
        model = Model(name, op.get("summary") or key, builder="request")
        path = schema["paths"][template]
        path_keys = set()
        for source in path.get("parameters", [])+op.get("parameters", []):
            parameter = deref(schema,source)
            field, location = parameter["name"], parameter["in"]
            require(location in {"path","query"}, f"unreviewed location {location}")
            require(parameter.get("explode",True) and parameter.get("style","form")=="form",
                    "unsupported parameter serialization")
            if location == "path":
                path_keys.add("{"+field+"}")
                require(parameter.get("required"),"path parameter not required")
                if field in {"zone","region"}:
                    continue
            description = parameter.get("description","")
            kind = self.kind(schema,parameter["schema"],field,name,True,0,description)
            model.append(Property(field,location.title(),kind,parameter.get("required",False),description))
        require(path_keys == {p for p in template.split("/") if p.startswith("{")},
                f"path substitution mismatch {key}")
        if group := op.get("x-exactly-one-query"):
            require(set(group)<={p.name for p in model.fields if p.where=="Query"},"dangling query group")
            model.mandatory.append(group)
        content, body = body_type(schema,op.get("requestBody",{}))
        if content is None:
            return model,"None"
        require(method not in {"GET","HEAD"},"unexpected read body")
        if content=="*/*":
            require(key.endswith("/SetServerUserData") and body.get("format")=="binary",
                    "unreviewed raw control operation")
            model.append(Property("bytes","Raw",Type("Binary"),True,"Raw user-data bytes"))
            return model,"Binary"
        node,_,null = unwrap(schema,body)
        require(not null and node["type"]=="object" and not node.get("additionalProperties"),
                "unreviewed root object")
        self.properties(model,schema,node,True,set(REQUIRED.get(key,"").split()) | presence)
        if key == "vpc_gw/v2/Api/UpdateIP":
            gateway, = (f for f in model.fields if f.name == "gateway_id")
            require(gateway.kind.kind == "Uuid" and "Empty string to detach" in gateway.help,
                    "review gateway IP detach semantics")
            gateway.kind.kind = "UuidOrDetach"
        return model,"Json"

    def operation(self, entry: dict, schema: dict, row: dict, wire: dict):
        key = operation_key(entry,row)
        method,path = row["method"],row["path"]
        item = schema["paths"][path]
        op = item[method.lower()]
        require(wire["id"]==key and wire["auth"]=="X-Auth-Token" and wire["method"]==method
                and wire["path"]==path and op["operationId"]==row["operation_id"]
                and wire["authority"]=="api.scaleway.com","wrong operation or audience")
        presence = required_fields(entry,schema,row,op)
        call, mode = self.inputs(schema,key,path,method,op,frozenset(presence))
        query = query_plan(entry, schema, row)
        call.groups.extend(query["exclusive"])
        call.mandatory.extend(query["mandatory"])
        for field in call.fields:
            if field.where=="Query" and field.name in query["csv"]:
                require(field.kind==Type("String"),"CSV must not discard scalar constraints")
                field.kind=Type("Csv")
                field.help+=" Supply separate values without embedded commas."
        require(call.name not in self.models, "duplicate operation")
        self.models[call.name] = call
        status, = [code for code in op["responses"] if code.startswith("2")]
        media,raw = body_type(schema,op["responses"][status])
        reply = ("Json" if media else "Empty")+status.lower()
        require(reply in {"Json200","Json201","Json2xx","Empty204","Empty2xx"},
                "unreviewed success policy")
        if file_modes(entry,schema,row).get(status) == "raw":
            # Instance v1 uses a File schema for arbitrary bytes on the wire.
            reply = "Binary200"
            output = self.record(schema,{"type":"object"},None,"RawUserData",False,0)
        elif media:
            node,ref,nullable = unwrap(schema,raw)
            require(not nullable and node["type"]=="object" and not node.get("additionalProperties"),
                    "unreviewed response envelope")
            output = self.record(schema,node,ref,call.name+"Response",False,0)
        else:
            output = self.record(schema,{"type":"object"},None,"Empty",False,0)
        risk = wire["effect"]
        stage = " Experimental SDK contract." if entry.get("experimental") else ""
        call.help = f"{call.help} ({risk['risk']})." + stage
        self.calls.append(Call(call,output,wire,risk,locations(path,item,op),mode,reply))
