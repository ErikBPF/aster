"""Exercise explicit model completion and target switches without a live helper."""
import os
from pathlib import Path

from playwright.sync_api import expect, sync_playwright

server = Path(__file__).resolve().parents[1] / 'crates/server'
assert 'Scenario: Switch engines mid-completion' in (server / 'assets/sql-completion.feature').read_text()
with sync_playwright() as pw:
    browser = pw.chromium.launch(executable_path=os.environ.get('ASTER_BROWSER_EXECUTABLE'))
    page = browser.new_page()
    errors = []
    page.on('pageerror', lambda error: errors.append(str(error)))
    page.set_content("""
        <label><select id="notebook-engine" data-current="batch"></select></label>
        <div id="notebook-data"><select class="catalog-context"><option>lake</option></select>
        <select class="query-schema"><option>sales</option></select></div>
        <select id="helper"><option>model</option></select>
        <div id="cells"></div><div id="status"></div>
    """)
    page.evaluate("""() => {
      window.requests = [];
      window.fetch = async (url, options) => {
        if (url === '/api/engines') return Response.json([{id:'batch',kind:'spark'},{id:'warehouse',kind:'trino'}]);
        requests.push([url, JSON.parse(options.body)]);
        return new Promise(resolve => { window.reply = () => resolve(Response.json({sql:'order_id FROM orders'})); });
      };
    }""")
    page.add_script_tag(path=server / 'assets/app.js')
    assert page.evaluate("tokenBefore('SELECT `orders`.or', 18)") == '`orders`.or', 'Backtick qualifier dropped'
    page.evaluate("""() => {
        autosaveBlocked = true;
        helperReady = true; savedHelper = 'model'; helpers = [{id:'model'}];
        const cell = cellTemplate('a','SELECT ');
        cellsRoot.append(cell);
        cell.querySelector('.editor').setSelectionRange(7,7);
        cell.querySelector('.out-content').innerText = 'PRIVATE ROW';
    }""")
    button = page.get_by_role('button', name='Complete SQL', exact=True)
    assert button.count() == 1, 'Explicit SQL completion missing'
    button.click()
    page.evaluate("notebookEngine.value = 'warehouse'; reply()")
    expect(button).to_be_enabled()
    editor = page.locator('.editor')
    expect(editor).to_have_value('SELECT ')
    insert = page.get_by_role('button', name='Insert suggestion')
    expect(insert).to_have_count(0)
    button.click()
    page.evaluate('reply()')
    expect(editor).to_have_value('SELECT ')
    insert.click()
    expect(editor).to_have_value('SELECT order_id FROM orders')
    page.evaluate('undoCellOperation()')
    expect(editor).to_have_value('SELECT ')
    requests = page.evaluate('requests')
    assert [url for url, _ in requests] == ['/api/ai', '/api/ai']
    for (_, body), engine in zip(requests, ['batch', 'warehouse']):
        assert body['target'] == {'engine': engine, 'catalogContext': 'lake', 'schema': 'sales'}
        assert 'PRIVATE ROW' not in str(body)
    assert page.evaluate('''qualifiedToken("select o.id from orders as o", "o.i")''') == "orders.i"
    page.evaluate("""() => {
        const cell = notebookCells()[0];
        appendSqlSuggestions(document.body, '```sql\\nSELECT 8\\n```', cell);
    }""")
    editor.fill('SELECT 77;')
    replace = page.get_by_role('button', name='Replace cell SQL')
    replace.click()
    assert editor.input_value() == 'SELECT 77;', 'stale reply replaced an edited cell'
    expect(page.locator('.suggestion-actions')).to_contain_text('SELECT 77;')
    replace.click()
    expect(editor).to_have_value('SELECT 8')
    assert not errors, errors
    print('PASS Switch engines mid-completion')
    browser.close()
