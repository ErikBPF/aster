"""Exercise the stdio protocol against a disposable, authenticated Aster HTTP fixture."""
import json
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import parse_qs, urlsplit

from mcp_client import mcp_client

if not __debug__:
    raise SystemExit("MCP tests require Python assertions")

passed = set()
TARGET = dict(catalog="shop", namespace="views", table="Sales")
VIEW = dict(name="Sales", measures=[dict(name="Sales.count")],
            dimensions=[dict(name="Sales.month", type="time"), dict(name="Sales.region", type="string")],
            segments=[dict(name="Sales.paid")])


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        assert self.headers["Content-Type"] == "application/json"
        assert self.rfile.read(int(self.headers["Content-Length"])) == b"{}"
        self.do_GET()

    def do_GET(self):
        url = urlsplit(self.path)
        q = parse_qs(url.query)
        assert not {"cursor", "pageSize"}.intersection(q)
        cookie = self.headers.get("Cookie")
        if cookie not in ("aster_session=fixture", "aster_session=reader") or self.server.expired:
            self.send_error(401)
            return
        if url.path == "/api/engines":
            body = [dict(id="trino", kind="trino", endpoint="private")]
        elif url.path == "/api/catalog/tree":
            body = dict(catalogs=[dict(id="shop", kind="cube", semanticViews=True), dict(id="raw", kind="mock"), dict(id="restricted", kind="cube")], namespaces=[dict(token="views")],
                        tables=[dict(name="Sales"), dict(name="Stock")])
            if self.server.changed:
                body["catalogs"].reverse()
        elif url.path == "/api/catalog/detail":
            self.server.detail_calls += 1
            assert all(q[k] == [v] for k, v in TARGET.items())
            body = dict(details=dict(table="Sales", semanticView=VIEW, baseLocation="private"),
                        permissions=dict(contract=dict(id="orders", path="private")),
                        history="private")
            if q.get("facet") == ["preview"]:
                assert self.command == "POST" and q["expected_digest"] == ["a" * 64]
                body = dict(status="available", rows=[[5]], history="private")
            elif q.get("facet") == ["lineage"]:
                body = dict(status="available", upstream=[])
        elif url.path == "/api/notebooks":
            body = ["weekly"] if cookie == "aster_session=fixture" else ["daily"]
        elif url.path == "/api/notebooks/weekly":
            if cookie != "aster_session=fixture":
                self.send_error(403)
                return
            body = dict(id="weekly", title="Orders", cells=[dict(id="a", sql="SELECT 5"),
                                                          dict(id="b", sql="private")])
        else:
            self.send_response(302)
            self.send_header("Location", "/api/notebooks/weekly")
            self.end_headers()
            return
        self.send_response(200)
        self.send_header("ETag", '"abc"')
        self.end_headers()
        self.wfile.write(json.dumps(body).encode())


def client(server, *flags, session="fixture"):
    return mcp_client(f"http://127.0.0.1:{server.server_port}", session, *flags,
                      forbidden=("private", "fixture"))


def check(server, *flags):
    with client(server, *flags) as (call, tools):
        assert "run_sql" not in tools
        assert call("list_engines")[0]["id"] == "trino"
        assert call("list_catalogs")[0]["id"] == "shop"
        assert call("list_schemas", catalog="shop")[0]["token"] == "views"
        assert call("list_tables", catalog="shop", namespace="views")[0]["name"] == "Sales"
        assert call("get_table_metadata", **TARGET)["table"] == "Sales"
        assert call("get_contract", **TARGET)["id"] == "orders"
        assert call("get_lineage", **TARGET)["upstream"] == []
        assert call("list_views", catalog="shop")[0]["name"] == "Sales"
        call("list_views", True, catalog="raw")
        call("list_views", True, catalog="restricted")
        call("list_tables", True, catalog="shop", namespace="cubes")
        call("list_schemas", True, catalog="restricted")
        assert call("describe_view", **TARGET) == VIEW
        assert call("prepare_query", **TARGET, measure="Sales.count")["measures"] == ["Sales.count"]
        call("prepare_query", True, **TARGET, measure="Hidden.count")
        monthly = dict(**TARGET, measure="Sales.count", dimension="Sales.month", segment="Sales.paid")
        assert call("prepare_query", **monthly, granularity="month") == {
            "measures": ["Sales.count"], "segments": ["Sales.paid"],
            "timeDimensions": [{"dimension": "Sales.month", "granularity": "month"}],
        }
        assert tools["prepare_query"]["properties"]["granularity"]["enum"] == [
            "day", "week", "month", "quarter", "year"]
        assert call("prepare_query", **monthly)["dimensions"] == ["Sales.month"]
        call("prepare_query", True, **monthly, granularity="hour")
        call("prepare_query", True, **TARGET, measure="Sales.count", granularity="month")
        for override in (dict(dimension="Sales.region"), dict(dimension="Hidden.date"),
                         dict(segment="Hidden.paid"), dict(segment="Sales.count")):
            call("prepare_query", True, **{**monthly, **override}, granularity="month")
        before = server.detail_calls
        for catalog in ("raw", "restricted"):
            call("prepare_query", True, **{**monthly, "catalog": catalog}, granularity="month")
        assert server.detail_calls == before
        passed.add("monthly")
        assert call("list_notebooks") == ["weekly"]
        assert call("get_notebook", notebook="weekly")["revision"] == "abc"
        call("get_notebook", True, notebook="redirect")
        call("get_notebook", True, notebook="../engines")
        call("get_table_metadata", True, **TARGET, arbitrary="forbidden")
        call("get_notebook", True, notebook="weekly", revision="old", cell="a")
        call("preview_table", True, **{**TARGET, "table":"other"})
        if flags:
            assert call("preview_table", **TARGET)["rows"] == [[5]]
            call("preview_table", True, **TARGET)
            assert call("get_notebook", notebook="weekly", revision="abc", cell="a")["sql"] == "SELECT 5"
            server.expired = True
            call("list_notebooks", True)
            passed.add("scopes")
        else:
            assert "preview_table" not in tools
            call("get_notebook", True, notebook="weekly", revision="abc", cell="a")
            passed.add("discovery")


def pages(server):
    with client(server) as (call, tools), client(server, session="reader") as (reader, _):
        assert call("list_notebooks") == ["weekly"]
        assert reader("list_notebooks") == ["daily"]
        reader("get_notebook", True, notebook="weekly")
        catalogs = call("list_catalogs")
        assert reader("list_catalogs") == catalogs
        first = call("list_catalogs", pageSize=1)
        assert first["items"] == catalogs[:1]
        cursor = first["nextCursor"]
        reader("list_catalogs", True, cursor=cursor)
        second = call("list_catalogs", cursor=cursor)
        assert second["items"] == catalogs[1:2]
        assert call("list_catalogs", cursor=second["nextCursor"]) == {"items": catalogs[2:]}
        call("list_catalogs", True, cursor=cursor)
        for name, args in (("list_engines", {}), ("list_schemas", {"catalog":"shop"}),
                           ("list_tables", {"catalog":"shop", "namespace":"views"}),
                           ("list_views", {"catalog":"shop"}), ("list_notebooks", {})):
            assert call(name, pageSize=100, **args) == {"items": call(name, **args)}
            assert tools[name]["properties"]["pageSize"]["maximum"] == 100
        for size in (False, True, 0, 101, "1", 2.5, None):
            call("list_catalogs", True, pageSize=size)
        call("list_catalogs", True, cursor="unknown")
        oldest = call("list_catalogs", pageSize=1)["nextCursor"]
        for _ in range(32):
            newest = call("list_catalogs", pageSize=1)["nextCursor"]
        call("list_catalogs", True, cursor=oldest)
        assert call("list_catalogs", cursor=newest)["items"] == catalogs[1:2]
        cursor = call("list_views", catalog="shop", pageSize=1)["nextCursor"]
        assert call("list_views", catalog="shop", cursor=cursor) == {"items": [{"name": "Stock"}]}
        call("get_table_metadata", True, **TARGET, pageSize=1)
        cursor = call("list_views", catalog="shop", pageSize=1)["nextCursor"]
        call("list_tables", True, catalog="shop", namespace="views", cursor=cursor)
        cursor = call("list_tables", catalog="raw", namespace="sales", pageSize=1)["nextCursor"]
        call("list_tables", True, catalog="raw", namespace="other", cursor=cursor)
        cursor = call("list_catalogs", pageSize=1)["nextCursor"]
        server.changed = True
        assert call("list_catalogs") == list(reversed(catalogs))
        call("list_catalogs", True, cursor=cursor)
        server.changed = False
        cursor = call("list_catalogs", pageSize=1)["nextCursor"]
        server.expired = True
        call("list_catalogs", True, cursor=cursor)
        server.expired = False
        passed.add("paging")


with HTTPServer(("127.0.0.1", 0), Handler) as fixture:
    fixture.expired = False
    fixture.changed = False
    fixture.detail_calls = 0
    threading.Thread(target=fixture.serve_forever, daemon=True).start()
    pages(fixture)
    check(fixture)
    check(fixture, "--cell", "weekly", "abc", "a", "--preview", "shop", "views", "Sales", "a" * 64)
    fixture.shutdown()
scenarios = ("discovery", "scopes", "monthly", "paging")
assert passed == set(scenarios)
for scenario in scenarios:
    print("PASS", scenario)
print("MCP discovery and scoped reads passed")
