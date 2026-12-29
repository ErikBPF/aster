"""Explicit localhost demo: creates a notebook, skill and model; executes synthetic SQL."""
import argparse
import csv
from contextlib import contextmanager
from http.server import ThreadingHTTPServer
import runpy
import socket
import subprocess
import tempfile
import threading
import json
import os
import re
import time
from pathlib import Path
from playwright.sync_api import sync_playwright, expect


@contextmanager
def demo(isolated):
    if not isolated:
        out = Path('/tmp/aster-mock-assistant-e2e')
        out.mkdir(exist_ok=True)
        yield 'http://localhost:8081', out
        return

    # Aster allows exactly this development endpoint. Acquire it before starting
    # the app so a busy port can never redirect a test to a standing service.
    handler = runpy.run_path(str(Path(__file__).parent / 'fixtures/mock-assistant.py'))['Handler']
    with ThreadingHTTPServer(('127.0.0.1', 7778), handler) as model, tempfile.TemporaryDirectory() as tmp:
        with socket.socket() as sock:
            sock.bind(('127.0.0.1', 0))
            host = f'127.0.0.1:{sock.getsockname()[1]}'
        env = dict(PATH=os.environ['PATH'], HOME=tmp, RUST_LOG='info',
                   ASTER_BIND=host, ASTER_METRICS_BIND='127.0.0.1:0',
                   ASTER_IDP_KIND='none', ASTER_DEV_LOGIN='1', ASTER_MOCK_ASSISTANT='1',
                   ASTER_NOTEBOOK_DIR=tmp+'/notebooks', ASTER_METADATA_STORE='memory',
                   ASTER_STATE_STORE='memory', ASTER_CONVERSATION_STORE='memory',
                   ASTER_ENGINES='mock-local;mock;local', ASTER_CATALOGS='mock-local;mock;local',
                   ASTER_CATALOG_BINDINGS='mock-local;mock-local;mock-local;unprotected',
                   ASTER_GRANTS='alice:mock-local')
        binary = Path(os.environ.get('ASTER_SERVER_BIN', 'target/debug/aster-server')).resolve()
        log = Path(tmp) / 'server.log'
        with log.open('w') as output, subprocess.Popen([binary], cwd=tmp, env=env,
                stdout=output, stderr=subprocess.STDOUT) as app:
            server = threading.Thread(target=model.serve_forever, daemon=True)
            server.start()
            try:
                for _ in range(150):
                    if app.poll() is not None:
                        raise RuntimeError('Disposable Aster exited before readiness')
                    if f'aster-server listening on {host}' in log.read_text():
                        break
                    time.sleep(.1)
                else:
                    raise TimeoutError('Disposable Aster did not bind its loopback address')
                yield 'http://' + host, Path(tmp)
            finally:
                app.terminate()
                model.shutdown()
                server.join()


if not __debug__:
    raise SystemExit('Mock assistant checks require Python assertions')
parser = argparse.ArgumentParser()
parser.add_argument('--isolated', action='store_true')
args = parser.parse_args()
with demo(args.isolated) as (base, out), sync_playwright() as pw:
    browser = pw.chromium.launch(headless=True, executable_path=os.environ['ASTER_BROWSER_EXECUTABLE'])
    page = browser.new_page(viewport={'width': 1600, 'height': 1100})
    errors, queries = [], []
    page.on('pageerror', lambda error: errors.append(str(error)))
    page.on('request', lambda req: queries.append(req.post_data_json) if req.url == base+'/api/query' else None)
    page.goto(base+'/dev-login?subject=alice&roles=admin')
    def rpc(method, body):
        r = page.request.post(base+'/aster.v1.Aster/'+method, data=body)
        assert r.ok, (method, r.status, r.text())
        return r.json()
    policy = rpc('GetPersonalModelPolicy', {})
    if not policy.get('canRegister'):
        rpc('PutPersonalModelPolicy', {'expectedRevision': policy.get('revision', '0'), 'subjects': sorted(set(policy.get('subjects', [])+['alice'])), 'teams': policy.get('teams', [])})
    rpc('PutPersonalModel', {'id': 'mock-assistant', 'baseUrl': 'http://127.0.0.1:7778/v1', 'model': 'aster-mock-assistant', 'token': ''})
    title = 'Demo orders SQL'
    existing = [s for s in rpc('ListSkills', {}).get('skills', []) if s['title'] == title]
    if existing:
        skill = rpc('GetSkill', {'id': existing[0]['id'], 'revision': '1'})
        assert skill['instructions'].startswith('ASTER_DEMO_READ_ONLY_V1')
    else:
        skill = rpc('PutSkill', {'title': title, 'expectedRevision': '0', 'instructions': 'ASTER_DEMO_READ_ONLY_V1\nGenerate one read-only SELECT with explicit columns and LIMIT 10. Use the attached orders reference. Explain that output is synthetic and require review before execution.', 'references': [{'name': 'references/orders.md', 'content': 'ASTER_DEMO_ORDERS_V1\nTable: "mock-local".aster_demo.orders\nColumns: order_id bigint, customer varchar, region varchar, total decimal(12,2), placed_at timestamp. Synthetic demo data only.'}]})
    notebook = 'mock-assistant-demo-'+str(int(time.time()))
    r = page.request.put(base+'/api/notebooks/'+notebook, headers={'if-none-match': '*'}, data={'id': notebook, 'title': 'Mock assistant — skill to SQL', 'engine': 'mock-local', 'context': {'catalog_context': 'mock-local', 'schema': 'aster_demo'}, 'cells': [{'id': 'c1', 'sql': ''}]})
    assert r.ok, (r.status, r.text())
    page.goto(base+'/notebooks/'+notebook)
    page.evaluate('clearTimeout(autosaveTimer); autosaveBlocked = true')
    page.locator('#chat-toggle').click()
    chat = page.locator('#chat-panel')
    chat.get_by_role('button', name=re.compile(r'^AI model:')).click()
    page.locator('#helper').select_option('personal/mock-assistant')
    page.keyboard.press('Escape')
    chat.get_by_role('button', name='Start a new session', exact=True).click()
    chat.get_by_role('button', name=re.compile(r'^Skills \(')).click()
    for box in chat.get_by_role('checkbox', name=re.compile(r'^Use ')).all():
        box.uncheck()
    page.keyboard.press('Escape')
    prompt = 'Generate a query listing the demo orders with customer, region, total and placement date.'
    page.locator('#chat-prompt').fill(prompt)
    page.locator('#chat-send').click()
    expect(chat.locator('.assistant').last).to_contain_text('enable the Demo orders SQL skill', timeout=15000)
    assert not queries, 'generation must not execute SQL'
    chat.get_by_role('button', name=re.compile(r'^Skills \(')).click()
    chat.get_by_role('checkbox', name='Use '+title, exact=True).check()
    chat.get_by_role('button', name='Versions for '+title, exact=True).click()
    chat.get_by_role('combobox', name='Version for '+title, exact=True).select_option('1')
    page.screenshot(path=str(out/'01-skill-selected.png'))
    page.keyboard.press('Escape')
    page.locator('#chat-prompt').fill(prompt)
    page.locator('#chat-send').click()
    reply = chat.locator('.assistant').last
    expect(reply).to_contain_text('received the read-only skill and orders reference (version 1)', timeout=15000)
    expect(reply).to_contain_text('LIMIT 10')
    assert not queries, 'assistant reply executed SQL automatically'
    page.screenshot(path=str(out/'02-generated-query.png'))
    reply.get_by_role('combobox', name='Destination for query 1', exact=True).select_option('c1')
    reply.get_by_role('button', name='Replace cell SQL', exact=True).click()
    cell = page.locator('.cell').first
    sql = cell.locator('.editor').input_value()
    assert 'FROM "mock-local".aster_demo.orders' in sql
    assert not queries, 'insertion executed SQL automatically'
    page.locator('#chat-close').click()
    with page.expect_response(base+'/api/query') as executed:
        cell.locator('[data-action=run]').click()
    response = executed.value
    assert response.ok, (response.status, response.text())
    result = response.json()
    assert len(queries) == 1 and queries[0]['sql'] == sql
    assert queries[0]['engine'] == 'mock-local'
    assert result['rows'] and 'Ada Lovelace' in json.dumps(result)
    expect(cell.locator('.out-content')).to_contain_text('Ada Lovelace')
    def download(label):
        with page.expect_download() as pending:
            cell.get_by_role('button', name=label, exact=True).press('Enter')
        return pending.value.path()

    cell.get_by_label('Filter rows').fill('us-east')
    with download('Download displayed rows as CSV').open(newline='') as source:
        rows = list(csv.reader(source))
    assert [row[1] for row in rows[1:]] == ['Grace Hopper', 'Katherine Johnson']
    exported = json.loads(download('Download all 6 returned rows as JSON').read_text())
    assert exported['rows'] == result['rows']
    cell.get_by_label('Result view').select_option('bar')
    cell.get_by_label('X column').select_option('1')
    cell.get_by_label('Y column').select_option('3')
    assert download('Download chart as PNG').read_bytes().startswith(b'\x89PNG\r\n\x1a\n')
    cell.get_by_label('View name').fill('Sales by customer')
    cell.get_by_role('button', name='Pin view', exact=True).press('Enter')
    assert len(queries) == 1, 'charting and downloads must reuse the returned rows'
    with page.expect_response(lambda r: r.url == base+'/api/notebooks/'+notebook and r.request.method == 'PUT') as saved:
        page.get_by_role('button', name='Save', exact=True).click()
    assert saved.value.ok, 'demo notebook save failed'
    persisted = page.request.get(base+'/api/notebooks/'+notebook)
    assert persisted.ok and persisted.json()['cells'][0]['sql'] == sql
    view = persisted.json()['cells'][0]['metadata']['resultView']
    assert view['kind'] == 'bar' and view['name'] == 'Sales by customer'
    assert 'us-east' not in persisted.text() and 'Ada Lovelace' not in persisted.text()
    page.screenshot(path=str(out/'03-engine-result.png'), full_page=True)
    session = rpc('ListConversations', {'notebook': notebook})['sessions'][0]
    history = rpc('GetConversation', {'notebook': notebook, 'session': session['id']})
    assert history['messages'][-1]['skills'] == [{'id': skill['id'], 'revision': '1'}], 'exact version pin missing from conversation'
    assert not errors, errors
    receipt = {'result': 'MOCK_ASSISTANT_E2E_OK', 'notebook': base+'/notebooks/'+notebook, 'skill': skill['id'], 'skill_revision': '1', 'model': 'personal/mock-assistant', 'query': sql, 'query_requests': len(queries), 'rows': len(result['rows']), 'javascript_errors': errors, 'limits': 'Deterministic model and synthetic mock-engine rows; no SQL semantics or real inference proved.'}
    (out/'receipt.json').write_text(json.dumps(receipt, indent=2))
    print(json.dumps(receipt))
    browser.close()
if args.isolated:
    print('FIXTURE_PASS mock_assistant_skill_sql')
