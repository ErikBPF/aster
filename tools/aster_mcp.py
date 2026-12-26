"""Single-user, read-only MCP over stdio. All authorization stays in Aster."""
import argparse
import hashlib
import http.client
import json
import os
import re
import secrets
import sys
import time
from urllib.parse import quote, urlencode, urlsplit

LIMIT = 1024 * 1024
MAX_PAGE = 100
# A process serves one immutable session. Retain only continuation metadata.
cursors = {}
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--cell", nargs=3, metavar=("NOTEBOOK", "REVISION", "CELL"))
parser.add_argument("--preview", nargs=4, metavar=("CATALOG", "NAMESPACE", "TABLE", "DIGEST"))
options = parser.parse_args()
preview_deadline = time.monotonic() + 300
if options.preview and not re.fullmatch(r"[a-f0-9]{64}", options.preview[3]):
    parser.error("Preview requires the admitted contract SHA-256")
url = urlsplit(os.environ.get("ASTER_URL", ""))
session = os.environ.pop("ASTER_SESSION", "")
if (not url.hostname or url.username is not None or url.query or url.fragment
        or not (url.scheme == "https" or (url.scheme == "http" and url.hostname in ("127.0.0.1", "::1")))
        or not re.fullmatch(r"[a-zA-Z0-9._=~-]+", session)):
    parser.error("Set ASTER_URL (HTTPS or loopback HTTP) and a valid ASTER_SESSION")


def request(path, *, preview=False, **params):
    transport = http.client.HTTPSConnection if url.scheme == "https" else http.client.HTTPConnection
    client = transport(url.hostname, url.port, timeout=12)
    try:
        endpoint = url.path.rstrip("/") + "/api/" + path
        if params:
            endpoint += "?" + urlencode(params)
        headers = {"Cookie": "aster_session=" + session, "Cache-Control": "no-store"}
        if preview:
            headers["Content-Type"] = "application/json"
            client.request("POST", endpoint, body=b"{}", headers=headers)
        else:
            client.request("GET", endpoint, headers=headers)
        response = client.getresponse()
        if response.status != 200:
            raise ValueError()
        raw = response.read(LIMIT + 1)
        if len(raw) > LIMIT:
            raise ValueError()
        return json.loads(raw), response.getheader("ETag", "").strip('"')
    finally:
        client.close()


def select(obj, *fields):
    return {key: obj[key] for key in fields if key in obj}


def notebook(notebook, revision=None, cell=None):
    if not re.fullmatch(r"[\w.-]+", notebook) or notebook in (".", ".."):
        raise ValueError()
    if cell and options.cell != [notebook, revision, cell]:
        raise ValueError()
    book, actual = request("notebooks/" + quote(notebook, safe=""))
    if not actual or book["id"] != notebook or (revision and actual != revision):
        raise ValueError()
    summary = dict(id=notebook, revision=actual, title=book["title"],
                   cells=[entry["id"] for entry in book["cells"]])
    if cell:
        entry, = [item for item in book["cells"] if item["id"] == cell]
        summary.update(cell=cell, sql=entry["sql"])
    return summary


TARGET = ("catalog", "namespace", "table")
GRAINS = ("day", "week", "month", "quarter", "year")
TOOLS = {
    "list_engines": ("Visible engines, optionally for one catalog.", (), ("catalog",)),
    "list_catalogs": ("Visible catalogs.", (), ()),
    "list_schemas": ("Schemas and namespace tokens. Supply a parent token to descend.", ("catalog",), ("namespace",)),
    "list_tables": ("Tables for an exact namespace token.", TARGET[:2], ()),
    "get_table_metadata": ("Table columns and types.", TARGET, ()),
    "get_contract": ("Admitted contract summary for a table.", TARGET, ()),
    "get_lineage": ("Recorded upstream and downstream tables.", TARGET, ()),
    "list_notebooks": ("Owned saved notebooks.", (), ()),
    "get_notebook": ("Saved revision and cell IDs. Source requires a local grant.", ("notebook",), ("revision", "cell")),
    "list_views": ("Published Cube views.", ("catalog",), ()),
    "describe_view": ("Published measures, dimensions and segments.", TARGET, ()),
    "prepare_query": ("Draft a Cube query without execution. Granularity requires a time dimension.",
                      TARGET + ("measure",), ("dimension", "granularity", "segment")),
}
if options.preview:
    TOOLS["preview_table"] = ("Bounded sample for the locally approved table.", TARGET, ())


def schema(name):
    description, required, optional = TOOLS[name]
    fields = {key: {"type": "string", "minLength": 1, "maxLength": 1024} for key in required + optional}
    if name.startswith("list_"):
        description += " Supply pageSize for items and optional nextCursor. Continue with the same filters and cursor."
        fields["pageSize"] = {"type": "integer", "minimum": 1, "maximum": MAX_PAGE}
        fields["cursor"] = {"type": "string", "minLength": 1, "maxLength": 64}
    if name == "prepare_query":
        fields["granularity"]["enum"] = GRAINS
    return dict(name=name, description=description, inputSchema=dict(
        type="object", properties=fields, required=required, additionalProperties=False))


def call(name, args):
    if not isinstance(args, dict):
        raise ValueError()
    if not name.startswith("list_") or not ("pageSize" in args or "cursor" in args):
        return fetch(name, args)
    offset = 0
    expected = None
    if "cursor" in args:
        tool, filters, size, offset, expected = cursors.pop(args.pop("cursor"))
        if name != tool or args != filters:
            raise ValueError()
    else:
        size = args.pop("pageSize")
        if type(size) is not int or not 1 <= size <= MAX_PAGE:
            raise ValueError()
    items = fetch(name, args)
    if not isinstance(items, list):
        raise ValueError()
    digest = hashlib.sha256(json.dumps(items, sort_keys=True, allow_nan=False).encode()).digest()
    if expected is not None and digest != expected:
        raise ValueError()
    end = offset + size
    page = {"items": items[offset:end]}
    if end < len(items):
        if len(cursors) >= 32:
            cursors.pop(next(iter(cursors)))
        token = secrets.token_urlsafe(24)
        cursors[token] = (name, args, size, end, digest)
        page["nextCursor"] = token
    return page


def fetch(name, args):
    _, required, optional = TOOLS[name]
    if not set(required) <= args.keys() <= set(required + optional):
        raise ValueError()
    if any(not isinstance(v, str) or not 0 < len(v) <= 1024 for v in args.values()):
        raise ValueError()
    if name == "list_engines":
        query = {"catalog_context": args["catalog"]} if args else {}
        return [select(e, "id", "kind", "health") for e in request("engines", **query)[0]]
    if name == "list_notebooks":
        return request("notebooks")[0]
    if name == "get_notebook":
        return notebook(**args)
    catalogs = request("catalog/tree")[0]["catalogs"]
    if name == "list_catalogs":
        return catalogs
    catalog, = [c for c in catalogs if c["id"] == args["catalog"]]
    if name in ("list_views", "describe_view", "prepare_query") and catalog["kind"] != "cube":
        raise ValueError()
    if name == "list_views":
        args = dict(args, namespace="views")
    if catalog["kind"] == "cube":
        if not catalog.get("semanticViews") or args.get("namespace", "views") != "views":
            raise ValueError()
        if name == "list_schemas":
            schemas = request("catalog/tree", **args)[0]["namespaces"]
            return [schema for schema in schemas if schema["token"] == "views"]
    if name.startswith("list_"):
        kind = "namespaces" if name == "list_schemas" else "tables"
        return request("catalog/tree", **args)[0][kind]
    target = select(args, *TARGET)
    if name in ("preview_table", "get_lineage"):
        if name == "preview_table":
            if (not options.preview or options.preview[:3] != [args[k] for k in TARGET]
                    or time.monotonic() >= preview_deadline):
                raise ValueError()
            target["expected_digest"] = options.preview[3]
            options.preview = None
        facet = "preview" if name == "preview_table" else "lineage"
        data = request("catalog/detail", preview=facet == "preview", **target, facet=facet)[0]
        if data["status"] != "available":
            return {"status": "unavailable"}
        if facet == "preview":
            return select(data, "status", "engine", "columns", "rows", "truncated")
        return select(data, "status", "source", "observedAt", "upstream", "downstream")
    data = request("catalog/detail", **target)[0]
    if name == "get_contract":
        return select(data["permissions"]["contract"], "id", "object", "version", "admission", "sha256")
    details = data["details"]
    if name == "get_table_metadata":
        return select(details, "catalog", "namespace", "table", "format", "schemaAvailable", "columns")
    view = details["semanticView"]
    if view["name"] != args["table"] or args["namespace"] != "views":
        raise ValueError()
    if name == "describe_view":
        return view
    query = {}
    grain = args.get("granularity")
    if grain and (grain not in GRAINS or "dimension" not in args):
        raise ValueError()
    for field in ("measure", "dimension", "segment"):
        if field not in args:
            continue
        key = field + "s"
        member, = [m for m in view[key] if m["name"] == args[field]]
        if field == "dimension" and grain:
            if member["type"] != "time":
                raise ValueError()
            query["timeDimensions"] = [dict(dimension=args[field], granularity=grain)]
        else:
            query[key] = [args[field]]
    return query


def dispatch(msg):
    reply = dict(jsonrpc="2.0", id=None)
    if not isinstance(msg, dict) or msg.get("jsonrpc") != "2.0" or not isinstance(msg.get("method"), str):
        return dict(reply, error=dict(code=-32600, message="Invalid request"))
    if "id" not in msg:
        return None
    reply["id"] = msg["id"]
    method = msg["method"]
    if method == "initialize":
        result = dict(protocolVersion="2025-03-26", capabilities={"tools": {}},
                      serverInfo=dict(name="aster", version="1"))
    elif method == "ping":
        result = {}
    elif method == "tools/list":
        result = {"tools": [schema(name) for name in TOOLS]}
    elif method == "tools/call":
        try:
            params = msg["params"]
            value = call(params["name"], params.get("arguments", {}))
            result = dict(content=[dict(type="text", text=json.dumps(value, allow_nan=False))])
        except (ValueError, KeyError, TypeError, AttributeError, OSError, http.client.HTTPException):
            result = dict(isError=True, content=[dict(type="text", text="Invalid or unavailable Aster request")])
    else:
        return dict(reply, error=dict(code=-32601, message="Method not found"))
    return dict(reply, result=result)


while line := sys.stdin.buffer.readline(LIMIT + 1):
    try:
        if len(line) > LIMIT:
            sys.exit("MCP request too large")
        reply = dispatch(json.loads(line))
        if reply:
            print(json.dumps(reply, allow_nan=False), flush=True)
    except (ValueError, RecursionError):
        print('{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}', flush=True)
