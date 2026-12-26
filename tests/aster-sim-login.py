#!/usr/bin/env python3
"""Run the signed-in orders walkthrough against the local simulation stack."""

import csv
import json
import os
import re
import uuid

from playwright.sync_api import TimeoutError as PWTimeout
from playwright.sync_api import expect, sync_playwright

from mcp_client import mcp_client

if not __debug__:
    raise SystemExit("Simulation checks require Python assertions")

ASTER = "http://127.0.0.1:8080"
USER = "alice"
PASSWORD = "sim-alice-password"


def login(page):
    page.goto(ASTER + "/login", wait_until="networkidle")
    page.locator('input[name="uidField"]').fill(USER)
    page.get_by_role("button", name="Log in", exact=True).click()
    page.get_by_role("button", name="Continue", exact=True).wait_for()
    page.locator('input[name="password"]').fill(PASSWORD)
    try:
        page.get_by_role("button", name="Continue", exact=True).click(timeout=5000)
    except PWTimeout:
        pass
    # The sim flow may show a consent stage; accept it if it appears. If the
    # provider redirects straight back, the Aster heading is already visible.
    for _ in range(20):
        if page.url.startswith(ASTER):
            break
        for name in ("Continue", "Authorize", "Allow"):
            button = page.get_by_role("button", name=name, exact=True)
            if button.count() and button.first.is_visible():
                try:
                    button.first.click(timeout=3000)
                except PWTimeout:
                    pass
                break
        page.wait_for_timeout(500)
    page.wait_for_url(ASTER + "/", timeout=30000)
    page.get_by_role("heading", name="Notebooks", exact=True).wait_for()


def check_narrow_layout(page):
    original = page.viewport_size
    page.set_viewport_size(dict(width=390, height=840))
    expect(page.locator(".nav")).to_be_visible()
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth"), "Page overflow"
    page.set_viewport_size(original)


def analyze_orders(page):
    """Use the seeded orders and keep the notebook available after the walkthrough."""
    queries = []
    page.on("request", lambda r: queries.append(r) if r.url == ASTER + "/api/query" else None)
    page.goto(ASTER + "/catalog?catalog=polaris&namespace=sales&table=orders")

    def button(name):
        return page.get_by_role("button", name=name, exact=True)

    pane = page.locator(".detail-pane")
    button("Preview").click()
    expect(pane).to_contain_text("Preview unavailable")
    expect(button("Preview")).to_be_focused()
    check_narrow_layout(page)
    button("Lineage").click()
    expect(pane).to_contain_text("Lineage unavailable")
    button("Ask about this table").click()
    name = "orders-" + uuid.uuid4().hex[:8]
    page.get_by_label("New notebook ID").fill(name)
    button("Create notebook").click()
    page.wait_for_url(ASTER + "/notebooks/" + name + "*")
    expect(page.locator("#chat-prompt")).to_have_value(re.compile(".*orders.*", re.S))
    page.locator("#chat-close").click()
    cell = page.locator(".cell").first
    editor = cell.locator(".editor")
    expect(editor).to_have_value("SELECT * FROM `polaris`.`sales`.`orders` LIMIT 50")
    assert not queries, "Catalog navigation executed a query"
    editor.fill("SELECT orderstatus, COUNT(*) AS orders FROM `polaris`.`sales`.`orders` "
                "GROUP BY orderstatus ORDER BY orderstatus")
    with page.expect_response(ASTER + "/api/query", timeout=60000) as run:
        cell.locator("[data-action=run]").click()
    assert run.value.ok, run.value.status
    rows = run.value.json()["rows"]
    assert [row[0] for row in rows] == ["F", "O", "P"] and sum(row[1] for row in rows) == 15000

    def download(label):
        with page.expect_download() as event:
            button(label).click()
        return event.value.path()

    with download("Download displayed rows as CSV").open(newline="") as source:
        assert list(csv.reader(source))[1:] == [[status, str(n)] for status, n in rows]
    assert json.loads(download("Download all 3 returned rows as JSON").read_text())["rows"] == rows
    cell.get_by_label("Result view").select_option("bar")
    cell.get_by_label("X column").select_option("0")
    cell.get_by_label("Y column").select_option("1")
    assert download("Download chart as PNG").read_bytes().startswith(b"\x89PNG\r\n\x1a\n")
    cell.get_by_label("View name").fill("Orders by status")
    button("Pin view").click()
    chart = cell.get_by_role("img", name=re.compile("^Orders by status"))
    expect(chart).to_have_attribute("aria-description", ", ".join(f"{key}: {n}" for key, n in rows))
    check_narrow_layout(page)
    with page.expect_response(lambda r: r.url.endswith("/api/notebooks/" + name)
                              and r.request.method == "PUT") as saved:
        button("Save").click()
    assert saved.value.ok
    notebook = page.request.get(ASTER + "/api/notebooks/" + name).json()
    assert notebook["cells"][0]["metadata"]["resultView"]["kind"] == "bar"
    assert len(queries) == 1, "Downloads or pinning repeated the query"
    print("Orders by status OK", name, "CSV JSON PNG")
    session = next(c["value"] for c in page.context.cookies(ASTER) if c["name"] == "aster_session")
    with mcp_client(ASTER, session) as (call, tools):
        assert "preview_table" not in tools
        assert "polaris" in [item["id"] for item in call("list_catalogs")]
        assert "starrocks" in [item["id"] for item in call("list_engines", catalog="polaris")]
        assert "sales" in [item["token"] for item in call("list_schemas", catalog="polaris")]
        target = dict(catalog="polaris", namespace="sales")
        assert "orders" in [item["name"] for item in call("list_tables", **target)]
        detail = call("get_table_metadata", **target, table="orders")
        assert "orderstatus" in [col["name"] for col in detail["columns"]]
        assert name in call("list_notebooks")
        summary = call("get_notebook", notebook=name)
        assert summary["cells"] == ["c1"] and "sql" not in summary
    print("MCP discovery OK")


def main() -> int:
    with sync_playwright() as pw:
        executable = os.environ.get("PLAYWRIGHT_CHROMIUM", "")
        browser = pw.chromium.launch(
            headless=True, executable_path=executable or None
        )
        page = browser.new_page(viewport={"width": 1440, "height": 1000})
        login(page)
        result = page.evaluate(
            """async () => {
              const r = await fetch('/api/query', {
                method: 'POST',
                headers: {'content-type': 'application/json'},
                body: JSON.stringify({
                  engine: 'starrocks',
                  sql: 'SELECT COUNT(*) AS n FROM polaris.sales.orders'
                })
              });
              return {status: r.status, body: await r.json()};
            }"""
        )
        assert result["status"] == 200, result["status"]
        assert result["body"].get("rows") == [[15000]], "Expected 15,000 seeded orders"
        print(json.dumps(result))
        analyze_orders(page)
        page.screenshot(path="/tmp/aster-sim-ui.png", full_page=True)
        browser.close()
    print("aster-sim-login OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
