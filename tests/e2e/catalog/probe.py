"""Check the disposable unprotected Iceberg catalog through Aster."""
import contextlib
import json
import os
from pathlib import Path
import re
import runpy
import select
import subprocess
import sys
import tempfile


@contextlib.contextmanager
def forward(kube, namespace, service, remote):
    # Let kubectl bind a free loopback port before handing it to Aster.
    command = [*kube, "-n", namespace, "port-forward", "--address=127.0.0.1", f"svc/{service}", f":{remote}"]
    with subprocess.Popen(command, stdout=subprocess.PIPE, text=True) as child:
        try:
            if not select.select([child.stdout], [], [], 90)[0]:
                raise TimeoutError(service)
            match = re.match(r"Forwarding from 127\.0\.0\.1:(\d+) -> ", child.stdout.readline())
            if not match:
                raise RuntimeError(f"could not forward {service}")
            yield f"http://127.0.0.1:{match[1]}"
        finally:
            child.terminate()


def verify(request, snapshot):
    tables = json.loads(request("/api/catalogs/polaris/namespaces/sales/tables"))
    matches = [t for t in tables if t["namespace"] == "sales" and t["name"] == "e2e_rows"]
    assert len(matches) == 1 and matches[0]["format"] == "iceberg", "missing Iceberg fixture"
    assert isinstance(snapshot, int) and snapshot > 0, "missing Polaris current snapshot"

    def query(engine, sql):
        result = json.loads(request("/api/query", dict(engine=engine, catalog_context="polaris", sql=sql)))
        assert not result["truncated"], engine
        return result["rows"]

    # The fresh CTAS has exactly one snapshot. Comparing rows alone could pass
    # for two independent copies of the same fixture.
    for engine, sql in (
        ("trino", 'SELECT CAST(snapshot_id AS varchar) FROM polaris.sales."e2e_rows$snapshots"'),
        ("spark", "SELECT CAST(snapshot_id AS string) FROM polaris.sales.e2e_rows.snapshots"),
    ):
        assert query(engine, sql) == [[str(snapshot)]], f"{engine} snapshot mismatch"
        rows = query(engine, "SELECT id, label FROM polaris.sales.e2e_rows ORDER BY id")
        assert rows == [[1, "alpha"], [2, "beta"]], f"{engine} row mismatch"


def main(context):
    if not __debug__:
        raise SystemExit("Require Python assertions")
    subprocess.run(["bash", "tests/e2e/guard.sh", context], check=True)
    kube = ["kubectl", "--context", context]
    fixtures = runpy.run_path("tests/bdd-fixtures.py")
    polaris = runpy.run_path("tests/polaris-delta-live.py")
    setup = json.loads(subprocess.check_output([*kube, "-n", "polaris", "get", "deploy/polaris-setup", "-o", "json"]))
    credentials = {v["name"]: v["value"] for v in setup["spec"]["template"]["spec"]["containers"][0]["env"]}
    assert credentials["CLIENT_ID"] == "root", "unexpected local Polaris client"
    secret = credentials["CLIENT_SECRET"]
    with contextlib.ExitStack() as stack:
        work = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        rest = stack.enter_context(forward(kube, "polaris", "polaris", 8181))
        trino = stack.enter_context(forward(kube, "trino", "trino", 8080))
        spark = stack.enter_context(forward(kube, "spark-jobs", "spark-connect-aster", 15002))
        token = polaris["token"](rest, {"V9C_POLARIS_SECRET": secret})
        path = "/api/catalog/v1/quickstart_catalog/namespaces/sales/tables/e2e_rows"
        metadata = polaris["api"](rest, path, token=token)["metadata"]
        env = dict(PATH=os.environ["PATH"], HOME=str(work), ASTER_NOTEBOOK_DIR=str(work / "books"),
                   ASTER_METRICS_BIND="127.0.0.1:0", ASTER_GRANTS="alice:trino,alice:spark",
                   ASTER_ENGINES=f"trino;trino;{trino},spark;spark;{spark}",
                   ASTER_CATALOGS=f"polaris;polaris;{rest};quickstart_catalog;;root:{secret}",
                   ASTER_CATALOG_BINDINGS="polaris;trino;polaris;unprotected,polaris;spark;polaris;unprotected")
        with fixtures["server"](work, env) as request:
            verify(request, metadata["current-snapshot-id"])
    print("E2E_CASE catalog_iceberg")


if __name__ == "__main__":
    main(sys.argv[1])
