"""Exercise the server's browser assets with a synthetic, offline result."""
import csv
import json
import os
from pathlib import Path

from playwright.sync_api import expect, sync_playwright

server = Path(__file__).resolve().parents[1] / 'crates/server'
data = {'columns': [{'name': 'Month', 'type': 'text'}, {'name': 'Orders', 'type': 'int'}],
        'rows': [[f'{"private" if i < 12 else "other"}-{i}', i] for i in range(50)],
        'truncated': True}


def render(page, result=data):
    page.evaluate("data => renderResult(document.querySelector('.out'), data, 42)", result)


def download(page, name):
    with page.expect_download() as pending:
        page.get_by_role('button', name=name).click()
    assert 'truncated' in pending.value.suggested_filename
    return pending.value.path()


def partial(page):
    render(page)
    assert page.get_by_label('Filter rows').count() == 1, 'Missing result filter'
    page.get_by_label('Filter rows').fill('private')
    page.get_by_label('Sort column').select_option('1')
    page.get_by_label('Descending').check()
    page.get_by_text('Columns', exact=True).click()
    page.get_by_role('button', name='Move Orders left').click()
    expect(page.locator('tbody tr')).to_have_count(12)
    expect(page.locator('tbody tr').first.locator('td').first).to_have_text('11')
    with download(page, 'Download displayed rows as CSV').open(newline='') as source:
        rows = list(csv.reader(source))
        assert len(rows) == 13 and rows[0] == ['Orders', 'Month'] and rows[1] == ['11', 'private-11']
    assert json.loads(download(page, 'Download all 50 returned rows as JSON').read_text()) == data
    page.get_by_label('Result view').select_option('line')
    expect(page.get_by_role('img')).to_have_accessible_name('Orders by Month · 12 of 50 rows · truncated')
    assert download(page, 'Download chart as PNG').read_bytes().startswith(b'\x89PNG')
    page.get_by_role('button', name='Collapse output').click()
    expect(page.get_by_label('Filter rows')).to_be_hidden()
    page.get_by_role('button', name='Expand output').click()
    page.get_by_role('button', name='Clear displayed output').click()
    expect(page.locator('.out-content')).to_be_empty()
    render(page, {'columns': [], 'rows': [], 'truncated': False})
    page.get_by_role('button', name='Clear displayed output').click()
    expect(page.locator('.out-content')).to_be_empty()


def saved(page):
    render(page)
    assert page.get_by_label("Result view").count() == 1, "Missing saved view control"
    page.get_by_label('Result view').select_option('bar')
    expect(page.get_by_role('img')).to_be_visible()
    page.get_by_label('Filter rows').fill('private')
    page.get_by_label('View name').fill('Monthly')
    page.get_by_role('button', name='Pin view').click()
    expect(page.get_by_role('img')).to_have_accessible_name('Monthly · 12 of 50 rows · truncated', timeout=1200)
    expect(page.get_by_role('group', name='Download')).to_be_visible()
    page.set_viewport_size(dict(width=390, height=840))
    assert page.locator('canvas').evaluate('e => e.getBoundingClientRect().right <= innerWidth')
    metadata = page.evaluate('cellsFromDom()[0].metadata')
    assert metadata['note'] == 'keep' and metadata['resultView']['name'] == 'Monthly'
    assert 'private' not in json.dumps(metadata)
    render(page)
    expect(page.get_by_label('Result view')).to_have_value('bar')
    expect(page.get_by_label('Filter rows')).to_have_value('')
    expect(page.locator('.result-stale')).to_be_hidden()
    for selector in ('.catalog-context', '.query-schema'):
        for index in (1, 0):
            page.locator(selector).select_option(index=index)
            page.evaluate('setDirty(true)')
            assert page.locator('.result-stale').is_visible() == bool(index), selector
    page.locator('.editor').fill('SELECT 2')
    expect(page.locator('.result-stale')).to_be_visible()
    render(page, {**data, 'columns': [data['columns'][0], {'name': 'Orders', 'dataType': 'text'}]})
    expect(page.locator('.out-meta')).to_contain_text('remap')
    expect(page.get_by_label('Result view')).to_have_value('table')


def incompatible(page):
    render(page, {**data, 'rows': [['A', 1], ['A', 2], ['B', None]]})
    assert page.get_by_label("Aggregation").count() == 1, "Missing aggregation control"
    page.get_by_label('Result view').select_option('line')
    expect(page.locator('.out-body')).to_contain_text('Duplicate')
    expect(page.get_by_role('button', name='Download chart as PNG')).to_be_disabled()
    page.get_by_label('Aggregation').select_option('sum')
    expect(page.get_by_role('img')).to_be_visible()
    page.get_by_label('Y column').select_option('0')
    expect(page.locator('.out-body')).to_contain_text('numeric')
    expect(page.get_by_role('button', name='Download chart as PNG')).to_be_disabled()
    render(page, {**data, 'rows': [[2, 12], [3, 42]]})
    page.get_by_label('Result view').select_option('scatter')
    expect(page.get_by_role('img')).to_be_visible()


def distinct_series(page):
    page.evaluate("""() => {
        const ctx = CanvasRenderingContext2D.prototype;
        const fill = ctx.fillRect;
        ctx.fillRect = function(x, y, width, height) {
            // Exclude the background and horizontal grid lines.
            if (height > 1 && height < this.canvas.height) (this.canvas.bars ??= []).push(height);
            return fill.call(this, x, y, width, height);
        };
        const original = ctx.fillText;
        ctx.fillText = function(text, ...args) {
            if (text.startsWith('● ')) (this.canvas.legend ??= []).push(text);
            return original.call(this, text, ...args);
        };
    }""")
    render(page, {**data, 'columns': data['columns'] + [{'name': 'Region', 'type': 'text'}],
                  'rows': [['Jan', 1, None], ['Jan', 1, None], ['Jan', 4, '∅']]})
    page.get_by_label('Result view').select_option('bar')
    page.get_by_label('Series').select_option('2')
    page.get_by_label('Aggregation').select_option('sum')
    canvas = page.get_by_role('img')
    legend = canvas.evaluate('c => c.legend')
    assert legend == ['● ∅', '● "∅"'], legend
    first, second = canvas.evaluate('c => c.bars')
    assert second == 2 * first, (first, second)
    assert download(page, 'Download chart as PNG').read_bytes().startswith(b'\x89PNG')


def integers(page):
    for workspace in [False, True]:
        page.evaluate("""async workspace => {
          const durable = workspace ? {} : null, nb = {id:'orders'};
          const cell = document.querySelector('.cell');
          cell.legacyEngine = 'trino';
          const columns = [{name:'month',type:'text'},{name:'id',type:'bigint'}];
          const row = '["Jan",9007199254740993]';
          const fetch = async () => new Response(`{"columns":${JSON.stringify(columns)},"rows":[${row}],"truncated":true}`);
          const workspaceRpc = async () => ({columns, rowsJson:[row], truncated:true});
          const saveDurable = async () => {}, recordState = () => {};
          const running = eval('(' + window.run.toString() + ')')(document.querySelector('.cell-select'));
          cell.legacyEngine = 'spark';
          await running;
        }""", workspace)
        assert page.locator('.result-stale').is_visible(), 'Engine changed during execution'
        assert '9007199254740993' in download(page, 'Download displayed rows as CSV').read_text()
        assert json.loads(download(page, 'Download all 1 returned rows as JSON').read_text())['rows'][0][1] == '9007199254740993'
        page.get_by_label('Result view').select_option('bar')
        expect(page.get_by_role('button', name='Download chart as PNG')).to_be_disabled()

    ids = ['-10000000000000000', '-9007199254740993', '42', '9007199254740993', '10000000000000000']
    render(page, {'columns': [{'name':'id', 'type':'BIGINT'}],
                  'rows': [[ids[4]], [42], [ids[1]], [ids[3]], [ids[0]]]})
    page.get_by_label('Sort column').select_option('0')
    assert page.locator('tbody td').all_text_contents() == ids, 'BIGINT sorting lost numeric order'
    page.get_by_label('Descending').check()
    assert page.locator('tbody td').all_text_contents() == ids[::-1]


bindings = {'Export a partial view': partial, 'Reopen a named view without storing rows': saved,
            'Avoid misleading charts': incompatible,
            'Sum null and literal series separately': distinct_series,
            'Preserve large integers on both query paths': integers}
feature = (server / 'assets/result-views.feature').read_text()
titles = [line.split('Scenario: ')[1] for line in feature.splitlines() if 'Scenario: ' in line]
assert titles == list(bindings)
with sync_playwright() as pw:
    browser = pw.chromium.launch(executable_path=os.environ.get('ASTER_BROWSER_EXECUTABLE'))
    for title in titles:
        page = browser.new_page()
        errors, requests = [], []
        page.on('pageerror', lambda error: errors.append(str(error)))
        page.set_content("""
          <div id="notebook-data">
            <select class="catalog-context"><option>lake</option><option>warehouse</option></select>
            <select class="query-schema"><option>sales</option><option>returns</option></select>
          </div>
          <main id="cells"></main>""")
        page.add_style_tag(path=server / 'assets/app.css')
        page.add_script_tag(path=server / 'assets/app.js')
        page.evaluate("""() => {
          cellsRoot.innerHTML = `<section class="cell">
            <input class="cell-select" type="checkbox">
            <div class="cell-body">
              <textarea class="editor">SELECT 1</textarea>
              <div class="out">
                <span class="prompt out">Out [1]</span>
                <div class="out-content"></div>
              </div>
            </div>
          </section>`;
          document.querySelector('.cell').metadata={note:'keep'};
          wireEditor(document.querySelector('.editor'));
        }""")
        page.on('request', lambda req: requests.append(req.url) if req.url.startswith('http') else None)
        bindings[title](page)
        assert not errors and not requests, (errors, requests)
        page.close()
        print('PASS', title)
    browser.close()
