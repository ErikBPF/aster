"""Playwright over a loopback Aster router and its real catalog tree endpoint."""
import os
import sys

from playwright.sync_api import expect, sync_playwright


url, case = sys.argv[1:]
with sync_playwright() as playwright:
    browser = playwright.chromium.launch(executable_path=os.environ.get("ASTER_BROWSER_EXECUTABLE"))
    page = browser.new_page(extra_http_headers={"x-aster-subject": "alice", "x-aster-roles": "editor"})
    response = page.goto(url)
    assert response.status == 200
    catalog = page.locator('.catalog-node[data-name="polaris-local"]')
    expect(catalog.get_by_role("button", name="polaris-local", exact=True)).to_be_visible()
    if case == "outage":
        expect(catalog).to_contain_text("unavailable")
        assert "stack backtrace" not in page.locator("body").inner_text()
    elif case == "namespaces":
        expect(catalog.locator(".schema-node")).to_have_count(0)
        catalog.get_by_role("button", name="Expand polaris-local").click()
        for name in ("sales", "inventory"):
            catalog.get_by_role("button", name=name, exact=True).click()
            expect(page).to_have_url(url + "?catalog=polaris-local&namespace=" + name)
            expect(page.locator("#catalog-detail h1")).to_contain_text(name)
    else:
        raise ValueError(case)
    browser.close()
print("PASS", case)
