#!/usr/bin/env python3
"""Real Authentik login to the Aster sim stack, then a StarRocks/Polaris query.

Run under a Python environment with Playwright, on the same host as the Aster
port-forward. This is evidence, not a standing test: it needs the sim stack.
"""

import json
import os
import sys

from playwright.sync_api import TimeoutError as PWTimeout
from playwright.sync_api import sync_playwright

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
        print(json.dumps(result))
        page.screenshot(path="/tmp/aster-sim-ui.png", full_page=True)
        browser.close()
        if result["status"] != 200:
            return 1
        rows = result["body"].get("rows")
        if rows != [[15000]]:
            print(f"unexpected rows: {rows}", file=sys.stderr)
            return 1
    print("aster-sim-login OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
