"""Drive the catalog and notebook assets with controlled session creation."""
import json
import os
from pathlib import Path
import sys
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright

APP = (Path(__file__).resolve().parents[1] / 'crates/server/assets/app.js').read_text()
BASE = 'http://aster.test'
SQL = 'SELECT "order_id" FROM "lake"."sales"."orders" LIMIT 50'
CATALOG = """
<button id="catalog-menu"></button><div id="catalog-page">
<aside id="catalog-rail"><input id="catalog-search"><div id="catalog-search-results" hidden></div>
<div id="catalog-tree"></div><p id="catalog-nav-status"></p></aside><div id="catalog-detail"></div></div>"""
NOTEBOOK = """
<div class="nb-bar"><label><select id="notebook-engine"></select></label><div id="notebook-data"></div>
<label><select id="helper"></select></label><button id="chat-toggle">Assistant</button></div>
<div id="status"></div><div id="cells"></div>
<aside id="chat-panel" hidden><div class="chat-heading"><button id="chat-close"></button>
<button id="chat-expand"></button></div><div id="chat-sessions"></div>
<div id="chat-history"></div><p id="chat-status"></p>
<div class="chat-attach"><select id="chat-cell"></select>
<button id="chat-fetch-query"></button><button id="chat-fetch-result"></button></div>
<form id="chat-form"><textarea id="chat-context"></textarea><textarea id="chat-prompt" maxlength="8192"></textarea>
<button type="submit" id="chat-send">Send</button></form></aside>"""


def check(browser, case):
    page = browser.new_page()
    page.set_default_timeout(5000)
    errors, calls, pending = [], [], []
    page.on('pageerror', lambda error: errors.append(str(error)))
    book = dict(id='study', engine='trino', context=dict(catalog_context='lake', schema='sales'),
                cells=[dict(id='c1', sql=SQL)])
    entity = dict(catalog='lake', namespace='sales', table='orders')

    def respond(route):
        req = route.request
        path = urlsplit(req.url).path
        if path == '/catalog':
            return route.fulfill(content_type='text/html', body=CATALOG + '<script src="/app.js"></script>')
        if path == '/notebooks/study':
            data = f'<script id="nb" data-content-revision="rev" type="application/json">{json.dumps(book)}</script>'
            return route.fulfill(content_type='text/html', body=NOTEBOOK + data + '<script src="/app.js"></script>')
        if path == '/app.js':
            return route.fulfill(content_type='text/javascript', body=APP + """
                if (nb) { autosaveBlocked = true; cellsRoot.append(cellTemplate('c1', nb.cells[0].sql)); }
            """)
        if path == '/api/notebooks/study' and req.method == 'PUT':
            book.update(req.post_data_json)
            return pending.append(route)
        if path.endswith('/NewConversation'):
            pending.append(route)
            return
        if path.endswith('/SendMessage') or path in ('/api/query', '/api/ai'):
            calls.append((path, req.post_data_json))
        if path == '/api/engines' and 'catalog_context=lake' not in req.url:
            return route.fulfill(json=[dict(id='other', kind='spark')])
        replies = {
            '/api/catalog/tree': dict(catalogs=[dict(id='lake')], namespaces=[dict(name='sales', token='sales')], tables=[dict(name='orders')]),
            '/api/catalog/detail': dict(entity=entity, level='table', details=dict(**entity, kind='mock'),
                                        history={}, docs={}, permissions=dict(engines=[dict(id='trino', granted=True, draftSql=SQL)])),
            '/api/catalogs': [dict(id='lake')],
            '/api/catalogs/lake/namespaces': [dict(name='sales')],
            '/api/engines': [dict(id='trino', kind='trino'), dict(id='spark', kind='spark')],
            '/api/llm': [dict(id='helper')],
            '/api/notebooks/study/helper': dict(helper='helper'),
            '/aster.v1.Aster/GetConversation': dict(id='session'),
            '/aster.v1.Aster/SendMessage': dict(id='session'),
        }
        route.fulfill(json=replies.get(path, {}))

    page.route(BASE+'/**', respond)
    prompt = page.locator('#chat-prompt')
    if case == 'handoff':
        page.goto(BASE+'/catalog?catalog=lake&namespace=sales&table=orders')
        expect(page.get_by_role('button', name='Open in notebook')).to_be_visible()
        ask = page.get_by_role('button', name='Ask about this table', exact=True)
        assert ask.count() == 1, 'Missing catalog-to-assistant action'
        ask.click()
        page.get_by_label('New notebook ID').fill('study')
        with page.expect_request(lambda req: req.method == 'PUT'):
            page.get_by_role('button', name='Create notebook').click()
        assert page.get_by_label('New notebook ID').is_disabled(), 'ID editable during save'
        assert page.get_by_label('Notebook engine').is_disabled(), 'Engine editable during save'
        pending.pop().fulfill(json=dict(content_revision='rev'))
        page.wait_for_url(BASE+'/notebooks/study*')
        expect(prompt).to_be_visible()
        page.wait_for_function("document.querySelector('#chat-prompt').value.includes('orders')")
        assert 'trino' in prompt.input_value() and SQL in prompt.input_value()
        expect(page.locator('#notebook-engine option[value="spark"]')).to_have_count(1, timeout=1800)
        assert not pending and not calls and not errors, (calls, errors)
        assert '#' not in page.url and set(book) == {'id', 'title', 'context', 'engine', 'cells'}
        assert book['cells'] == [dict(id='c1', sql=SQL, engine=None)]
        assert page.evaluate('contractForTurn()') == {}
        page.wait_for_function('chatPanel.skillPicker?.defaultsReady && chatPanel.skillPicker.ready')
        page.evaluate("""() => {
          notebookEngine.value = 'spark';
          notebookEngine.dispatchEvent(new Event('change'));
        }""")
        page.locator('#chat-send').click()
        expect(page.locator('#chat-status')).to_contain_text('changed', timeout=1500)
        assert not pending and not calls, 'Unreviewed question survived a target change'
        page.goto(BASE+'/notebooks/study?reopen=1#ask=stale&prompt=untrusted')
        expect(page.locator('#chat-panel')).to_be_hidden()
        expect(prompt).to_have_value('')
    elif case == 'cell':
        page.goto(BASE+'/notebooks/study')
        page.evaluate('openCellChat(notebookCells()[0])')
        page.wait_for_function("document.querySelector('.cell-chat').skillPicker?.defaultsReady")
        question = page.locator('.cell-chat-prompt')
        question.fill('Explain the current query')
        with page.expect_request('**/NewConversation'):
            page.locator('.cell-chat-send').click()
        page.evaluate("document.querySelector('.editor').value = 'SELECT changed'")
        pending.pop().fulfill(json=dict(id='cell-session'))
        expect(question).to_be_enabled()
        assert not calls, 'Edited cell was shared during session creation'
        expect(question).to_have_value('Explain the current query')
    else:
        page.goto(BASE+'/notebooks/study')
        page.locator('#chat-toggle').click()
        page.wait_for_function('chatPanel.skillPicker?.defaultsReady && chatPanel.skillPicker.ready')
        prompt.fill('Question about orders')
        with page.expect_request('**/NewConversation'):
            page.locator('#chat-send').click()
        page.evaluate("notebookEngine.value = 'spark'")
        pending.pop().fulfill(json=dict(id='session'))
        expect(prompt).to_be_enabled()
        assert not calls, 'Changed engine still received the pending message'
        expect(prompt).to_have_value('Question about orders')
        expect(page.locator('#chat-status')).to_contain_text('changed')
        with page.expect_request('**/SendMessage'):
            page.locator('#chat-send').click()
        expect(prompt).to_have_value('')
        assert len(calls) == 1 and calls[0][1]['target']['engine'] == 'spark'
    assert not errors, errors
    page.close()
    print('CATALOG_ASK_OK', case)


with sync_playwright() as pw:
    chromium = pw.chromium.launch(executable_path=os.environ.get('ASTER_BROWSER_EXECUTABLE'))
    for name in sys.argv[1:] or ['handoff', 'switch', 'cell']:
        assert name in ('handoff', 'switch', 'cell')
        check(chromium, name)
    chromium.close()
