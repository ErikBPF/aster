"""Exercise the parity assertions offline. This does not run either engine."""
from pathlib import Path
import json
import runpy

if not __debug__:
    raise SystemExit("Require Python assertions")
verify = runpy.run_path(str(Path(__file__).with_name("probe.py")))["verify"]


def exercise(fault):
    calls = []

    def response(path, data=None):
        if path == "/api/catalogs/polaris/namespaces/sales/tables":
            return json.dumps([dict(name="e2e_rows", namespace="sales", format="delta" if fault == "format" else "iceberg")])
        assert path == "/api/query" and data["catalog_context"] == "polaris"
        engine = data["engine"]
        calls.append(engine)
        if "snapshot_id" in data["sql"]:
            rows = [["5" if fault == engine else "4"]]
        else:
            rows = [[1, "alpha"], [2, "beta"]]
            if fault == "order":
                rows.reverse()
        return json.dumps(dict(rows=rows, truncated=fault == "truncated"))

    verify(response, 4)
    assert calls == ["trino", "trino", "spark", "spark"]


exercise(None)
for fault in ("spark", "trino", "format", "order", "truncated"):
    try:
        exercise(fault)
    except AssertionError:
        continue
    raise AssertionError(f"accepted bad {fault} response")
print("CATALOG_PROBE_SELF_CHECK_OK")
