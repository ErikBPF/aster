"""Drive the Aster stdio process with a test session."""
import json
import os
import subprocess
import sys
from contextlib import contextmanager
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


@contextmanager
def mcp_client(url, session, *flags, forbidden=()):
    with subprocess.Popen([sys.executable, ROOT / "tools/aster_mcp.py", *flags],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                          env={**os.environ, "ASTER_URL": url,
                               "ASTER_SESSION": session}) as proc:
        def rpc(method, **params):
            req = dict(jsonrpc="2.0", method=method, params=params)
            if not method.startswith("notifications/"):
                req["id"] = 1
            print(json.dumps(req), file=proc.stdin, flush=True)
            if "id" in req:
                line = proc.stdout.readline()
                assert line, "stdio MCP server must answer initialize and tool requests"
                assert all(word not in line for word in forbidden)
                return json.loads(line)

        def call(name, denied=False, **args):
            msg = rpc("tools/call", name=name, arguments=args)
            if denied:
                assert "error" in msg or msg["result"].get("isError"), msg
                return
            assert not msg["result"].get("isError"), msg
            return json.loads(msg["result"]["content"][0]["text"])

        assert rpc("initialize", protocolVersion="2025-03-26", capabilities={},
                   clientInfo={"name":"test","version":"1"})["result"]["capabilities"] == {"tools": {}}
        rpc("notifications/initialized")
        tools = {t["name"]: t["inputSchema"] for t in rpc("tools/list")["result"]["tools"]}
        try:
            yield call, tools
        finally:
            proc.stdin.close()
            assert proc.wait(timeout=5) == 0
