"""Verify Polaris-backed reads and ODCS disclosure through independent OIDC sessions."""
import base64
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from playwright.sync_api import expect, sync_playwright

if not __debug__:
    raise SystemExit("StarRocks probes require Python assertions")

here = Path(__file__).resolve().parent
tests = here.parents[1]
sys.path.insert(0, str(tests))
spec = importlib.util.spec_from_file_location("sim", tests / "aster-sim-login.py")
sim = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sim)


def query(page, sql):
    return page.request.post(sim.ASTER + "/api/query", timeout=60000,
                             data=dict(engine="starrocks", catalog_context="polaris", sql=sql))


def denials(context, table):
    logs = subprocess.check_output(["kubectl", "--context", context, "-n", "polaris",
                                    "logs", "deployment/polaris", "--tail=-1"], text=True)
    return sum("Authorization denied for principal 'bob'" in line
               and f"missing TABLE_READ_DATA on TABLE_LIKE '{table}'" in line
               for line in logs.splitlines())


def check_compute(bob):
    # A rejected grant or expired Bob login must not pass as a table denial.
    control = query(bob, "SELECT 1")
    assert control.status == 200 and control.json()["rows"] == [[1]], "Bob cannot use compute"


def check_queries(context, alice, bob):
    check_compute(bob)
    # The only staged contract covers orders and customer. Region remains readable.
    region = query(alice, "SELECT regionkey FROM polaris.sales.region ORDER BY regionkey LIMIT 2")
    assert region.status == 200 and region.json()["rows"] == [[0], [1]], f"uncontracted region: HTTP {region.status}"
    for table, key in (("orders", "orderkey"), ("customer", "custkey")):
        # Read actual values. Iceberg can answer a bare count from metadata.
        sql = f"SELECT {key} FROM polaris.sales.{table} ORDER BY {key} LIMIT 2"
        result = query(alice, sql)
        assert result.status == 200 and result.json()["rows"] == [[1], [2]], f"Alice {table}: HTTP {result.status}"
        before = denials(context, table)
        denied = query(bob, sql)
        # StarRocks 4.2 can close its HTTP channel on a forbidden Iceberg load.
        # Require a new catalog denial for this user, privilege and exact table.
        assert denied.status in (400, 403, 502) and "rows" not in denied.json(), f"Bob {table}: HTTP {denied.status}"
        assert denials(context, table) > before, f"missing Polaris read denial for Bob on {table}"
    print("E2E_CASE starrocks_query", flush=True)


def rpc(page, method, data):
    response = page.request.post(sim.ASTER + "/aster.v1.Aster/" + method, data=data,
                                 headers={"connect-protocol-version": "1"})
    if response.status == 403:
        return None
    assert response.status == 200, f"{method}: HTTP {response.status}"
    return json.loads(response.json()["contextJson"])


def tables(page):
    response = page.request.get(sim.ASTER + "/api/catalogs/polaris/namespaces/sales/tables")
    assert response.status == 200, f"table list: HTTP {response.status}"
    return {item["name"] for item in response.json()}


def check_contract(alice, bob):
    from contracts import publish

    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp) / "expected"
        receipt = publish(folder, lambda _, data: data)
        selection = {key: receipt[key] for key in ("path", "sha256")}
        source = (folder / selection["path"]).read_text()
    assert {"orders", "customer"} <= tables(alice), "Alice missing sales tables"
    assert tables(bob) == {"orders"}, "Bob must see only orders"
    forbidden = re.compile("orders|customer|orderkey|custkey|/schema/|region|originalSource|physicalName", re.I)
    for page in (alice, bob):
        listing = rpc(page, "ListContracts", {})
        assert listing and len(listing["contracts"]) == 1, "expected one sales contract"
        contract = listing["contracts"][0]
        assert contract["id"] == "aster-sales" and selection.items() <= contract.items()
        if page is bob:
            assert not forbidden.search(json.dumps(listing)), "table disclosure in list"
    full = rpc(alice, "GetContract", selection)
    assert full and full["originalSource"] == source and full["declared"] == json.loads(source)
    partial = rpc(bob, "GetContract", selection)
    assert partial and partial["declared"] == {"id": "aster-sales", "version": receipt["version"]}
    assert set(partial) == {"declared", "provenance"}
    assert not forbidden.search(json.dumps(partial)), "table disclosure in detail"
    bob.goto(sim.ASTER + "/contracts")
    expect(bob.locator("#contract-selection option")).to_have_count(2)
    bob.locator("#contract-selection").select_option("0")
    details = bob.locator("#contract-details")
    expect(details).to_contain_text("aster-sales")
    expect(bob.locator("#contract-object option")).to_have_count(1)
    assert not forbidden.search(details.inner_text()), "table disclosure in rendered header"
    print("E2E_CASE starrocks_contract", flush=True)
    return selection, full


def main(context):
    subprocess.run(["bash", "tests/e2e/guard.sh", context], check=True)
    stored = subprocess.check_output(["kubectl", "--context", context, "-n", "aster",
                                      "get", "secret", "aster-e2e-bob", "-o", "jsonpath={.data.password}"])
    with sync_playwright() as pw:
        browser = pw.chromium.launch(
            executable_path=os.environ.get("PLAYWRIGHT_CHROMIUM") or os.environ.get("ASTER_BROWSER_EXECUTABLE"),
            args=["--no-sandbox", "--host-resolver-rules=MAP 127-0-0-1.sslip.io 127.0.0.1"])
        alice, bob = browser.new_page(), browser.new_page()
        for page, user, password in ((alice, sim.USER, sim.PASSWORD), (bob, "bob", base64.b64decode(stored).decode())):
            sim.USER, sim.PASSWORD = user, password
            try:
                sim.login(page)
            except Exception as exc:
                # Playwright call logs can include the value typed into a form.
                raise SystemExit(f"{user} login failed ({type(exc).__name__})") from None
        check_queries(context, alice, bob)
        selection, full = check_contract(alice, bob)
        subprocess.run([sys.executable, here / "identity.py", context, "revoke"], check=True)
        check_compute(bob)
        listing = rpc(bob, "ListContracts", {})
        assert listing and listing["contracts"] == [], "expected an empty authorized contract list"
        assert rpc(bob, "GetContract", selection) is None, "revoked selection still readable"
        assert rpc(alice, "GetContract", selection) == full, "Alice lost the full contract"
        bob.locator("#contract-refresh").click()
        expect(bob.locator("#contract-status")).to_have_text("No authorized contracts available.")
        expect(bob.locator("#contract-selection option")).to_have_count(1)
        expect(bob.locator("#contract-details")).to_be_empty()
        print("E2E_CASE starrocks_revoke", flush=True)
        browser.close()


if __name__ == "__main__":
    main(sys.argv[1])
