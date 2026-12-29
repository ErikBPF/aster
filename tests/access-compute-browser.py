"""The managed notebook picker follows catalog changes and ignores stale responses."""
import os
from pathlib import Path
from playwright.sync_api import sync_playwright, expect

with sync_playwright() as pw:
    browser = pw.chromium.launch(headless=True, executable_path=os.environ.get("ASTER_BROWSER_EXECUTABLE"))
    page = browser.new_page()
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    html = """
        <body data-managed="true">
        <div class="nb-bar"><label>Compute<select id="notebook-engine"></select></label>
        <label>Chat<select id="helper"></select></label><div id="notebook-data"></div></div><div id="cells"></div><p id="status"></p>
        <script id="nb" type="application/json">
        {"id":"one","title":"One","cells":[],"context":{"catalog_context":"sales"}}
        </script></body>"""
    page.set_content(html)
    page.evaluate("""() => {
      window.queries = [];
      window.fetch = async (url, options) => {
        if (url === '/api/query') {
          window.queries.push(JSON.parse(options.body));
          return Response.json({columns:[{name:'order_id',type:'int'}], rows:[[42]]});
        }
        if (url === '/api/notebooks/one') return Response.json({revision:'fixture'});
        if (url === '/api/catalogs/lake-a/namespaces') return Response.json([{name:'sales'}]);
        if (url === '/api/catalogs/lake-b/namespaces') return Response.json([{name:'metrics'}]);
        if (url === '/api/engines?catalog_context=lake-a') return Response.json([{id:'compute-a'}]);
        if (url === '/api/engines?catalog_context=lake-b') return Response.json([{id:'compute-b'}]);
        if (url === '/api/llm?action=chat') return Response.json([{id:'chat',ref:'shared/chat',scope:'shared'}]);
        if (url === '/api/llm') return Response.json([{id:'sql-only',ref:'shared/sql-only',scope:'shared'}]);
        if (url === '/api/catalogs') return Response.json([{id:'sales'}, {id:'research'}, {id:'lake-a'}, {id:'lake-b'}]);
        if (url === '/api/engines?catalog_context=sales') {
          return new Promise(resolve => {window.release = () => resolve(Response.json([{id:'east'}]));});
        }
        if (url === '/api/engines?catalog_context=research') return Response.json([{id:'west'}]);
        if (url === '/api/engines') return Response.json([{id:'forbidden'}]);
        return Response.json([]);
      };
    }""")
    page.add_script_tag(content=Path("crates/server/assets/app.js").read_text())
    page.locator(".catalog-context").evaluate("e => { e.value = 'research'; e.dispatchEvent(new Event('change')); }")
    picker = page.locator("#notebook-engine option")
    expect(page.locator('#notebook-engine option[value="west"]')).to_have_count(1, timeout=2000)
    page.evaluate("window.release()")
    assert picker.evaluate_all("options => options.map(o => o.value)") == ["", "west"]
    expect(page.locator('#helper option[value="shared/chat"]')).to_have_count(1, timeout=2000)
    assert not page.locator('#helper option[value="shared/sql-only"]').count()
    assert not errors, errors
    # First prove Run sends the chosen context to the query endpoint.
    page.evaluate("() => { cellsRoot.appendChild(cellTemplate('q1', '')); }")
    data = page.locator('#notebook-data .cell-data')
    context = page.locator('.catalog-context')
    schema = page.locator('.query-schema')
    engine = page.locator('#notebook-engine')
    editor = page.locator('.editor')
    run = page.locator('[data-action=run]')
    sql = "SELECT order_id FROM orders"
    data.click()
    context.select_option('lake-a')
    schema.select_option('sales')
    page.keyboard.press('Escape')
    page.get_by_role('button', name='Compute:').click()
    engine.select_option('compute-a')
    page.keyboard.press('Escape')
    editor.fill(sql)
    run.click()
    expect(page.locator('div.out')).to_contain_text('42')
    submitted = [{"sql": sql, "engine": "compute-a", "notebook": "one", "cell": "q1",
                  "catalog_context": "lake-a", "schema": "sales"}]
    assert page.evaluate('window.queries') == submitted

    data.click()
    context.select_option('lake-b')
    expect(schema.locator('option[value="metrics"]')).to_have_count(1)
    expect(engine.locator('option[value="compute-b"]')).to_have_count(1)
    expect(engine.locator('option[value="compute-a"]')).to_have_count(0)
    expect(schema.locator('option[value="sales"]')).to_have_count(0)
    expect(engine).to_have_value('')
    expect(schema).to_have_value('')
    page.keyboard.press('Escape')
    run.click()
    expect(page.locator('.out .err')).to_have_text('Select an available compute target before running.')
    expect(editor).to_have_value(sql)
    assert page.evaluate('window.queries') == submitted
    assert not errors, errors
    print("FIXTURE_PASS catalog_switch_invalidates_context")

    for catalog in ["gone", "sales"]:
        stale = browser.new_page()
        stale.on("pageerror", lambda error: errors.append(str(error)))
        stale.set_content(html.replace('"title":"One"', '"title":"One","engine":"revoked"').replace("sales", catalog))
        stale.evaluate("""() => {
          window.fetch = async url => Response.json(url === '/api/catalogs' ? [{id:'sales'}] :
              url.startsWith('/api/engines') ? [{id:'east'}] : []);
        }""")
        stale.add_script_tag(content=Path("crates/server/assets/app.js").read_text())
        expect(stale.locator('.catalog-context option[value="sales"]')).to_have_count(1)
        assert stale.locator('#notebook-engine option[value="revoked"]').count() == 0
        assert stale.locator('.catalog-context option[value="gone"]').count() == 0
        assert stale.locator('#notebook-engine').input_value() == ''
        assert stale.locator('#notebook-engine').evaluate("e => e.selectedOptions[0].disabled")
        assert stale.evaluate("notebookEngineId()") == "revoked"
        assert stale.evaluate("notebookContextFromDom().catalog_context") == catalog
        if catalog == 'gone':
            assert stale.locator('.catalog-context').evaluate("e => e.selectedOptions[0].disabled")
            stale.locator('.catalog-context').evaluate("e => { e.value = 'sales'; e.dispatchEvent(new Event('change')); }")
        expect(stale.locator('#notebook-engine option[value="east"]')).to_have_count(1)
        assert stale.locator('#notebook-engine').input_value() == ''
        assert not errors, errors
    browser.close()
print("managed compute browser OK")
