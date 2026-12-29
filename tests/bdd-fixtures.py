"""Verify the indexed fixture bindings against disposable services."""
import contextlib
import http.client
import http.server
import json
import os
from pathlib import Path
import re
import socket
import subprocess as sp
import tempfile
import threading
import time

BIN = Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "debug"
completed = []


def wait_for(check):
    deadline = time.monotonic() + 30
    while not check():
        if time.monotonic() >= deadline:
            raise AssertionError(f"fixture timed out on {check}")
        time.sleep(.2)


@contextlib.contextmanager
def container(image, port, *args):
    cid = sp.check_output(["podman", "run", "-d", "-p", f"127.0.0.1::{port}", *args, image], text=True).strip()
    try:
        mapped = sp.check_output(["podman", "port", cid, f"{port}/tcp"], text=True)
        yield cid, int(mapped.strip().split(":")[-1])
    finally:
        sp.run(["podman", "rm", "-fv", cid], check=True, stdout=sp.DEVNULL)


@contextlib.contextmanager
def process(binary, log, env):
    with log.open("w") as output:
        child = sp.Popen([BIN / binary], env=env, stdout=output, stderr=sp.STDOUT)
        try:
            yield child
        finally:
            child.terminate()
            child.wait(timeout=10)
            if child.returncode not in (0, -15):
                raise AssertionError(log.read_text())


class Trino(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200 if self.path == "/v1/info" else 404)
        self.end_headers()


def postgres(work, env):
    with container("docker.io/library/postgres:17-alpine", 5432, "-e", "POSTGRES_PASSWORD=disposable-test") as (cid, port):
        def sql(statement, database="postgres"):
            return sp.check_output(["podman", "exec", cid, "psql", "-XAtq", "-v", "ON_ERROR_STOP=1",
                                    "-U", "postgres", "-d", database, "-c", statement], text=True).strip()

        wait_for(lambda: sp.run(["podman", "exec", cid, "pg_isready", "-h", "127.0.0.1", "-U", "postgres"],
                                stdout=sp.DEVNULL).returncode == 0)
        env = dict(env, DATABASE_URL=f"postgres://postgres:disposable-test@127.0.0.1:{port}/postgres")
        log = work / "controller.log"
        # Reserve the endpoint without listening until we have observed the outage.
        with http.server.HTTPServer(("127.0.0.1", 0), Trino, bind_and_activate=False) as trino:
            trino.server_bind()
            endpoint = f"http://127.0.0.1:{trino.server_port}"
            controller = dict(env, ASTER_ENGINES=f"trino-local;trino;{endpoint};adhoc", ASTER_RECONCILE_SECONDS="1")
            with process("aster-controller", log, controller):
                wait_for(lambda: "reconcile pass complete" in log.read_text())
                engine = "SELECT health,endpoint,routing_group FROM engines WHERE id='trino-local'"
                assert sql(engine) == f"unavailable|{endpoint}|adhoc"
                completed.append("mirror_engine")
                assert sql("SELECT kind,health FROM catalogs WHERE id='demo'") == "mock|healthy"
                completed.append("mirror_catalog")
                trino.server_activate()
                thread = threading.Thread(target=trino.serve_forever, daemon=True)
                thread.start()
                try:
                    wait_for(lambda: sql(engine) == f"healthy|{endpoint}|adhoc")
                    completed.append("refresh_health")
                    sql("""INSERT INTO audit(subject,engine,sql,latency_ms,row_count,ok,created_at)
                           VALUES ('old','demo','select 1',1,1,true,now()-interval '31 days'),
                                  ('new','demo','select 1',1,1,true,now())""")
                    wait_for(lambda: sql("SELECT subject FROM audit") == "new")
                    completed.append("prune_expired")
                    # Keep a separate maintenance database available for recovery.
                    sql("ALTER DATABASE postgres ALLOW_CONNECTIONS false", "template1")
                    try:
                        sql("SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname='postgres'", "template1")
                        wait_for(lambda: "reconcile pass failed" in log.read_text())
                    finally:
                        sql("ALTER DATABASE postgres ALLOW_CONNECTIONS true", "template1")
                    sql("TRUNCATE engines")
                    wait_for(lambda: sql(engine) == f"healthy|{endpoint}|adhoc")
                    completed.append("retry_pass")
                finally:
                    trino.shutdown()
                    thread.join()

        env.update(ASTER_GRANTS="alice:trino-local", ASTER_CATALOG_BINDINGS="demo;trino-local;demo;unprotected")
        with server(work, env) as request:
            request("/api/query", {"engine": "trino-local", "sql": "select 42"})
        with server(work, env) as request:
            audit = json.loads(request("/api/audit"))
            assert any(row["subject"] == "alice" and row["engine"] == "trino-local" and row["ok"] for row in audit)
            completed.append("restart_audit")


@contextlib.contextmanager
def server(work, env):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]

    def request(path, data=None, status=200):
        with contextlib.closing(http.client.HTTPConnection("127.0.0.1", port, timeout=60)) as conn:
            role = "admin" if path == "/api/audit" else "editor"
            conn.request("POST" if data else "GET", path, json.dumps(data) if data else None,
                         {"Content-Type": "application/json", "Cookie": f"aster_subject=alice; aster_roles={role}"})
            response = conn.getresponse()
            body = response.read()
            assert response.status == status, (path, response.status, body)
            return body

    def ready():
        try:
            return bool(request("/healthz"))
        except ConnectionRefusedError:
            return False

    with process("aster-server", work / "server.log", dict(env, ASTER_BIND=f"127.0.0.1:{port}")):
        wait_for(ready)
        yield request


def spark(work, env):
    # Same pinned Spark Connect image as k8s/stack/spark-connect.yaml.
    image = "docker.io/apache/spark@sha256:bf9d035a7c32a8ca46aa58d6348182ffd7d2dff6409206ecfbb3915ff1fef211"
    with container(image, 15002, "--entrypoint", "/opt/spark/sbin/start-connect-server.sh",
                   "-e", "SPARK_NO_DAEMONIZE=1", "-e", "SPARK_MASTER=local[2]", "-e", "SPARK_LOCAL_DIRS=/tmp") as (cid, port):
        wait_for(lambda: "Spark Connect server started" in sp.check_output(
            ["podman", "logs", cid], stderr=sp.STDOUT, text=True))
        spark_url = f"http://127.0.0.1:{port}"
        env = dict(env, ASTER_ENGINES=f"spark-live;spark;{spark_url},trino-a;mock;local,spark-a;mock;local,spark-b;mock;local",
                   ASTER_CATALOGS="demo;mock;local,lake-a;mock;local,lake-b;mock;local",
                   ASTER_GRANTS="alice:spark-live,alice:trino-a,alice:spark-a,alice:spark-b",
                   ASTER_CATALOG_BINDINGS="demo;spark-live;demo;unprotected,lake-a;trino-a;lake-a;unprotected,"
                                          "lake-a;spark-a;lake-a;unprotected,lake-b;spark-b;lake-b;unprotected")
        with server(work, env) as request:
            for catalog, engines in [("lake-a", ["spark-a", "trino-a"]), ("lake-b", ["spark-b"])]:
                offered = json.loads(request("/api/engines?catalog_context=" + catalog))
                assert sorted(item["id"] for item in offered) == engines
            completed.append("connected_compute")

            def query(sql, status=200, **options):
                return json.loads(request("/api/query", dict(engine="spark-live", catalog_context="demo",
                                                             sql=sql, **options), status))

            result = query("select 1 as one, 'a' as letter")
            assert [c["name"] for c in result["columns"]] == ["one", "letter"]
            assert result["rows"] == [[1, "a"]]
            completed.append("spark_rows")
            result = query("select 1 as one, 1.5 as half, 'a' as letter, true as flag")
            assert {c["name"]: c["type"] for c in result["columns"]} == {
                "one": "int", "half": "decimal(2,1)", "letter": "string", "flag": "boolean"}
            assert result["rows"] == [[1, "1.5", "a", True]]
            completed.append("spark_native_types")
            result = query("select cast(1.5 as double) as half")
            assert result["columns"] == [{"name": "half", "type": "double"}]
            assert result["rows"] == [[1.5]]
            completed.append("spark_double")
            result = query("select explode(sequence(1, 5)) as n", max_rows=2)
            assert result["rows"] == [[1], [2]] and result["truncated"] is True
            completed.append("spark_cap")
            error = query("select * from missing_table", 400)
            assert "missing_table" in error["error"]
            assert query("select 1")["rows"] == [[1]]
            completed.append("spark_error")


def valkey(env):
    with container("docker.io/valkey/valkey:9.1.2-alpine", 6379) as (cid, port):
        wait_for(lambda: sp.run(["podman", "exec", cid, "valkey-cli", "ping"],
                                capture_output=True, text=True).stdout.strip() == "PONG")
        # Run only the freshly built test executable with isolated application settings.
        build = sp.check_output(["cargo", "test", "--workspace", "--lib", "--no-run", "--message-format=json"], text=True)
        binaries = [item["executable"] for line in build.splitlines()
                    if (item := json.loads(line)).get("reason") == "compiler-artifact"
                    and item["target"]["name"] == "aster_server" and item.get("executable")]
        binary, = binaries
        # The identity test checks an empty session index after revocation.
        for db, case in enumerate(("state::tests::replica_", "state::tests::sessions_are_shared_between_connections")):
            url = f"redis://127.0.0.1:{port}/{db}"
            report = sp.run([binary, case, "--ignored", "--test-threads=1"],
                            env=dict(env, ASTER_STATE_URL=url, ASTER_TEST_STATE_URL=url), stdout=sp.PIPE, text=True)
            print(report.stdout, flush=True)
            report.check_returncode()
            completed.extend(re.findall(r"^test (\S+) \.\.\. ok$", report.stdout, re.M))


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Fixture checks require Python assertions")
    with tempfile.TemporaryDirectory() as tmp:
        env = dict(PATH=os.environ["PATH"], HOME=tmp, ASTER_NOTEBOOK_DIR=tmp + "/books",
                   ASTER_ENGINES="trino-local;mock;local", ASTER_CATALOGS="demo;mock;local",
                   ASTER_METRICS_BIND="127.0.0.1:0")
        postgres(Path(tmp), env)
        spark(Path(tmp), env)
        valkey(env)
    for case, script in [("schema_search_path", "db-schema-search-path-postgres"), ("metadata_bootstrap", "metadata-bootstrap")]:
        sp.run(["bash", f"tests/{script}.sh"], check=True)
        completed.append(case)
    env = dict(os.environ, ASTER_TEST_WORKSPACE_BROWSER="1", ASTER_TEST_WORKSPACE_GIT="1",
               ASTER_WORKSPACE_DEMO="0", ASTER_SERVER_BIN=str((BIN / "aster-server").resolve()))
    env.pop("ASTER_TEST_WORKSPACE_S3_ENDPOINT", None)
    for command in (
        ["bash", "tests/compose-startup.sh"],
        ["bash", "tests/notebook-team-target-postgres.sh"],
        ["bash", "tests/workspace-postgres.sh"],
        ["bash", "tests/shared-model-postgres.sh"],
        ["bash", "tests/conversation-postgres.sh"],
        ["python3", "tests/access-compute-browser.py"],
        ["python3", "tests/trino-data-policy.py", "gate"],
        ["python3", "tests/polaris-delta-live.py"],
        ["python3", "tests/ai-registry-live-browser.py"],
        ["python3", "tests/mock-assistant-e2e.py", "--isolated"],
    ):
        result = sp.run(command, text=True, env=env, stdout=sp.PIPE)
        print(result.stdout, flush=True)
        result.check_returncode()
        completed.extend(re.findall(r"^FIXTURE_PASS (\S+)(?: [^\n]*)?$", result.stdout, re.M))
        completed.extend(re.findall(r"^test ((?:shared_models_pg|conversations)::tests::\w+) \.\.\. ok$", result.stdout, re.M))
    expected = re.findall(r"^- Fixture test `([^`]+)` for ", Path("docs/behavior-index.md").read_text(), re.M)
    assert expected and sorted(expected) == sorted(completed), (expected, completed)
    print("FIXTURE_BOUND_OK", *completed)
