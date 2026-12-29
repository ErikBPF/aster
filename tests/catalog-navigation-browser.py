"""Catalog UI regressions with real app.js and controlled API response ordering."""
import base64
import json
import os
import sys
from pathlib import Path
from playwright.sync_api import sync_playwright, expect

ROOT = Path(__file__).resolve().parents[1]
NESTED_NAMESPACE = '~WyJzYWxlcyIsImV1Il0'
HTML = '''<button id="catalog-menu"></button><div class="catalog-workspace" id="catalog-page" data-docs="enabled">
<aside class="catalog-rail" id="catalog-rail"><input id="catalog-search"><div id="catalog-search-results" hidden></div>
<div id="catalog-tree"></div><p id="catalog-nav-status"></p></aside><div class="catalog-detail" id="catalog-detail"></div></div>'''
FIXTURE = r'''
window.catalogFixture = {pending: {}, failTree: false, holdDetail: false, holdHistory: false, nested: false};
window.fetch = async (input, options = {}) => {
  const url = new URL(input, location.origin), q = url.searchParams, f = window.catalogFixture;
  const response = (value, status = 200) => new Response(JSON.stringify(value), {status});
  if (url.pathname === '/api/notebooks/test' && options.method === 'PUT') {
    f.saved = JSON.parse(options.body);
    return response({error:'Already exists'}, 409);
  }
  if (url.pathname === '/api/catalog/docs' && options.method === 'PUT') {
    if (f.versioned) {
      f.markdown = JSON.parse(options.body).markdown;
      return response({});
    }
    if (f.saveError) throw new Error('Network unavailable');
    return new Promise(resolve => { f.pending.save = () => resolve(response({})); });
  }
  if (url.pathname === '/api/catalog/tree') {
    if (q.get('all') === 'true') return response({catalogs: [{id:'lake', namespaces:[
      {name:'sales',token:'sales',tables:[{name:'orders'},{name:'customers'}]}]}]});
    if (!q.has('catalog')) return response({catalogs: [{id: 'lake', kind: 'mock'}]});
    if (f.holdTree) { f.treeCalls = (f.treeCalls || 0) + 1; return new Promise(resolve => { f.pending.tree = () => resolve(response({namespaces: [{name: 'sales', token: 'sales'}]})); }); }
    if (f.failTree) { f.failTree = false; return response({error: 'Temporary discovery failure'}, 503); }
    if (f.nested && !q.has('namespace')) return response({namespaces:[
      {name:'sales', token:'sales'}, {name:'empty', token:'empty'}]});
    if (q.get('namespace') === 'empty') return response({namespaces:[],tables:[]});
    if (!q.has('namespace')) return response({namespaces: [{name: 'sales', token: 'sales'}]});
    if (f.nested && q.get('namespace') === 'sales') return response({namespaces: [{name: 'sales.eu', token: '~WyJzYWxlcyIsImV1Il0'}], tables: [{name: 'orders'}]});
    if (f.nested) return response({tables: [{name: 'regional_orders'}]});
    return response({tables: [{name: 'orders'}, {name: 'customers'}]});
  }
  if (url.pathname === '/api/catalog/detail') {
    if (q.get('facet')) {
      if (q.get('facet') === 'preview' && (options.method !== 'POST' || q.get('expected_digest') !== 'abc')) return response({},403);
      f.facetCalls = (f.facetCalls || 0) + 1;
      if (f.failSample && q.get('facet') === 'preview') {
        f.failSample = false;
        return response({}, 502);
      }
      if (f.unavailable) return response({status:'unavailable'});
      if (q.get('facet') === 'preview') {
        return new Response('{"status":"available","engine":"test","columns":[{"name":"id","type":"bigint"}],"rows":[[789],[9007199254740993]],"truncated":true}');
      }
      return response({status:'available',source:'polaris',provenance:'declared',observedAt:123456,
        upstream:[{namespaceSegments:['sales'],table:'raw_orders',columns:[{from:'raw_id',to:'id'}]}],
        downstream:[{namespaceSegments:['sales'],table:'daily_orders',columns:[{from:'id',to:'order_key'}]}]});
    }
    if (f.holdDetail && q.get('table') === 'orders') return new Promise(resolve => { f.pending.detail = () => resolve(response({error: 'Old selection failed'}, 503)); });
    const entity = {catalog: q.get('catalog'), namespace: q.get('namespace'), table: q.get('table')};
    return response({entity, level: entity.table ? 'table' : 'catalog', details: {...entity, ...f.details, kind: 'mock', semanticView: f.view, previewEngine: 'trino'},
      docs: {enabled: true, markdown: f.markdown || 'Current ' + (entity.table || entity.catalog)}, assets: f.assets || [],
      history: {docs: [...(f.markdown ? [f.commit] : []),
        {oid: 'abc123', message: 'Earlier document', author: 'Alice', date: 'today'}], queries: []}, permissions: {metadata: 'visible', engines: f.engines || [{granted:true,id:'trino', draftSql:'SELECT * FROM sales.orders LIMIT 50'}],
        contract:entity.table ? {id:'orders',version:'1',object:'orders',sha256:'abc',pointer:'/schema/0',
          comparison:f.comparison || {status:'separate_facts',matched:[{declared:{physicalType:'int'},observed:{name:'id',type:'bigint'}}],declaredOnly:[],observedOnly:['amount'],unmappedDeclared:[]}} : null}});
  }
  if (url.pathname === '/api/catalog/docs' && f.holdHistory) return new Promise(resolve => { f.pending.history = () => resolve(response({document: {markdown: 'Old orders document'}})); });
  if (url.pathname === '/api/catalog/docs' && q.get('revision') === 'abc123')
    return response({document:{markdown:'Previous orders'}});
  return response({});
};
'''

with sync_playwright() as p:
    browser = p.chromium.launch(executable_path=os.environ.get('ASTER_BROWSER_EXECUTABLE'), headless=True)
    page = browser.new_page()
    page.route('http://aster.test/**', lambda route: route.fulfill(body=HTML, content_type='text/html'))
    failures = []

    def reset(*, vendor=False):
        page.goto('http://aster.test/catalog')
        page.evaluate(FIXTURE)
        if vendor:
            for name in ('marked', 'purify', 'mermaid'):
                page.add_script_tag(path=str(ROOT / f'crates/server/assets/vendor/{name}.min.js'))
        page.add_script_tag(content=(ROOT / 'crates/server/assets/app.js').read_text())
        expect(page.locator('.catalog-node')).to_have_count(1)

    def expand():
        page.locator('.catalog-node > .tree-row .tree-toggle').click()
        page.locator('.schema-node > .tree-row .tree-toggle').click()
        expect(page.locator('.table-node')).to_have_count(2)

    def handoff():
        page.goto('http://aster.test/notebooks/test#contract=abc&object=%2Fschema%2F0')
        page.set_content("""<details open><section id="contract-context">
          <select id="contract-selection"></select><select id="contract-object"></select>
          <details><pre id="contract-document"></pre></details>
          <div id="contract-preparation"></div><textarea id="contract-draft"></textarea>
          <div id="contract-review"></div><button id="contract-review-button"></button>
          <button id="contract-refresh"></button><span id="contract-status"></span>
          </section></details>""")
        page.evaluate("""() => {
          window.fetch = async url => {
            const replies = {ListContracts:{contracts:[{id:'orders',version:1,target:'lake',sha256:'abc',path:'sales'}]},
              GetContract:{declared:{schema:[{name:'orders'}]}}, PrepareContractQuery:{object:'/schema/0'}};
            const value = replies[url.split('/').pop()];
            return new Response(JSON.stringify({contextJson:JSON.stringify(value)}));
          };
        }""")
        page.add_script_tag(content=(ROOT / 'crates/server/assets/app.js').read_text())
        button = page.get_by_role('button', name='Use orders contract')
        expect(button).to_be_visible(timeout=2500)
        assert page.evaluate('contractForTurn()') == {}
        button.click()
        expect(page.locator('#contract-object')).to_have_value('/schema/0')
        assert page.evaluate('contractForTurn().contractSelection') == dict(path='sales',sha256='abc',object='/schema/0')
        assert '#' not in page.url

    def semantic_draft():
        reset()
        expand()
        page.evaluate('''catalogFixture.view = {name:'Sales',pack:'shop',
          measures:[{name:'Sales.count',description:'Orders placed'}],
          dimensions:[{name:'Sales.month',type:'time'}],segments:[{name:'Sales.paid'}]}''')
        page.get_by_role('button', name='orders', exact=True).click()
        expect(page.get_by_label('Measure', exact=True)).to_be_visible(timeout=1500)
        page.get_by_label('Dimension', exact=True).select_option('Sales.month')
        page.get_by_label('Time grain').select_option('month')
        page.get_by_label('Segment', exact=True).select_option('Sales.paid')
        assert page.get_by_label('Cube draft').evaluate('(el) => JSON.parse(el.textContent)') == {
            'measures':['Sales.count'], 'timeDimensions':[{'dimension':'Sales.month','granularity':'month'}],
            'segments':['Sales.paid']}
        assert page.evaluate('catalogFixture.facetCalls || 0') == 0

    def field_rules():
        reset()
        expand()
        page.evaluate('''catalogFixture.comparison = {
          status:'separate_facts',
          matched:[{declared:{name:'orderKey', physicalName:'id', logicalType:'integer',
            physicalType:'INT', primaryKey:true, primaryKeyPosition:0, required:true,
            classification:'internal', quality:[{type:'library',metric:'nullCount',mustBe:0}]},
            observed:{name:'id',type:'bigint'}}],
          declaredOnly:[{name:'discount',physicalName:'rebate',primaryKey:false,
            required:false,physicalType:'decimal',classification:'public'}],
          unmappedDeclared:[{name:'note', logicalType:'string',unique:false,
            description:'<img src=x onerror=alert(1)>',quality:[{description:'Text only'}]}],
          observedOnly:['legacy']
        }''')
        page.get_by_role('button', name='orders', exact=True).click()
        pane = page.get_by_role('region', name='ODCS field comparison')
        expect(pane).to_contain_text('type differs')
        expect(pane).to_contain_text('legacy')
        for name, summary, fields in [
            ('orderKey', ['id', 'INT', 'observed bigint'], ['Logical type integer', 'Primary key true',
             'Key position 0', 'Required true', 'Classification internal', 'Declared quality (not evaluated)', 'nullCount', '"mustBe":0']),
            ('discount', ['Declared only', 'rebate'], ['Primary key false', 'Required false',
             'Physical type decimal', 'Classification public']),
            ('note', ['No physical mapping'], ['Logical type string', 'Unique false',
             '<img src=x onerror=alert(1)>', 'Declared quality (not evaluated)', 'Text only'])
        ]:
            item = pane.locator('details').filter(has=page.locator('summary', has_text=name))
            expect(item).to_have_count(1, timeout=1500)
            for label in summary:
                expect(item.locator('summary')).to_contain_text(label)
            item.locator('summary').press('Enter')
            for label in fields:
                expect(item).to_contain_text(label, use_inner_text=True)
        expect(pane.locator('img')).to_have_count(0)
        assert page.evaluate('catalogFixture.facetCalls || 0') == 0

    def analysis():
        reset()
        expand()
        page.get_by_role('button', name='orders', exact=True).click()
        expect(page.get_by_role('button', name='Preview', exact=True)).to_be_visible(timeout=1500)
        expect(page.locator('.detail-pane')).to_contain_text('type differs')
        expect(page.locator('.detail-pane')).to_contain_text('amount')
        page.get_by_role('button', name='Preview', exact=True).press('Enter')
        tab = page.get_by_role('button', name='Preview', exact=True)
        expect(tab).to_be_focused(timeout=1200)
        expect(tab).to_have_attribute('aria-pressed', 'true')
        assert page.evaluate('catalogFixture.facetCalls || 0') == 0
        expect(page.locator('.detail-pane')).to_contain_text('trino', timeout=1300)
        page.evaluate('catalogFixture.failSample = true')
        page.get_by_role('button', name='Load sample').click()
        pane = page.locator('.detail-pane')
        retry = pane.get_by_role('button', name='Retry preview')
        expect(retry).to_be_visible(timeout=1500)
        assert page.evaluate('catalogFixture.facetCalls') == 1
        retry.click()
        expect(pane).to_contain_text('789')
        expect(pane.locator('tbody td').last).to_have_text('9007199254740993')
        expect(pane).to_contain_text('partial')
        expect(pane.get_by_role('region', name='Table preview')).to_have_attribute('tabindex', '0')
        page.get_by_role('button', name='Lineage').click()
        expect(pane).to_contain_text('sales.raw_orders')
        expect(pane).to_contain_text('sales.daily_orders')
        expect(pane).to_contain_text('Declared lineage')
        expect(pane).to_contain_text('raw_id → id')
        expect(pane).to_contain_text('id → order_key')
        expect(pane).not_to_contain_text('789')
        page.evaluate('catalogFixture.unavailable = true')
        page.get_by_role('button', name='Lineage').click()
        expect(pane).to_contain_text('unavailable')
        expect(pane).not_to_contain_text('raw_orders')
        page.get_by_role('button', name='Open in notebook').click()
        page.get_by_label('New notebook ID').fill('test')
        page.get_by_role('button', name='Create notebook').click()
        expect(pane).to_contain_text('Already exists')
        saved = page.evaluate('catalogFixture.saved')
        assert saved['context'] == {'catalog_context':'lake','schema':'sales'}
        assert saved['engine'] == 'trino' and saved['cells'][0]['sql'] == 'SELECT * FROM sales.orders LIMIT 50'
        assert '789' not in str(saved)

    def disclosure():
        reset()
        toggle = page.locator('.catalog-node > .tree-row .tree-toggle')
        toggle.click()
        expect(page.locator('.schema-node')).to_be_visible()
        toggle.click()
        expect(page.locator('.schema-node')).not_to_be_visible()
        expect(toggle).to_have_attribute('aria-expanded', 'false')
        expect(toggle).to_have_attribute('aria-label', 'Expand lake')
        toggle.click()
        expect(page.locator('.schema-node')).to_be_visible()

    def retry():
        reset()
        page.evaluate('catalogFixture.failTree = true')
        toggle = page.locator('.catalog-node > .tree-row .tree-toggle')
        toggle.click()
        expect(page.locator('#catalog-nav-status')).to_contain_text('Temporary')
        toggle.click()
        expect(page.locator('.schema-node')).to_be_visible()

    def pending_disclosure():
        reset()
        page.evaluate('catalogFixture.holdTree = true')
        toggle = page.locator('.catalog-node > .tree-row .tree-toggle')
        toggle.click()
        page.wait_for_function('() => Boolean(catalogFixture.pending.tree)')
        toggle.click()
        toggle.click()
        assert page.evaluate('catalogFixture.treeCalls') == 1, 'pending discovery must not run twice'
        page.evaluate('catalogFixture.pending.tree()')
        expect(page.locator('.schema-node')).to_have_count(1)
        expect(page.locator('.schema-node')).to_be_visible()

    def stale_error():
        reset()
        expand()
        page.evaluate('catalogFixture.holdDetail = true')
        page.get_by_role('button', name='orders', exact=True).click()
        page.wait_for_function('() => Boolean(catalogFixture.pending.detail)')
        page.get_by_role('button', name='customers', exact=True).click()
        expect(page.locator('#catalog-detail h1')).to_contain_text('customers')
        page.evaluate('catalogFixture.pending.detail()')
        expect(page.locator('.detail-tab.active')).to_have_text('Details')
        expect(page.locator('#catalog-detail h1')).to_contain_text('customers')

    def stale_history():
        reset()
        expand()
        page.get_by_role('button', name='orders', exact=True).click()
        page.get_by_role('button', name='History', exact=True).click()
        page.evaluate('catalogFixture.holdHistory = true')
        page.get_by_role('button', name='Earlier document', exact=True).click()
        page.wait_for_function('() => Boolean(catalogFixture.pending.history)')
        page.get_by_role('button', name='customers', exact=True).click()
        expect(page.locator('#catalog-detail h1')).to_contain_text('customers')
        page.evaluate('catalogFixture.pending.history()')
        expect(page.locator('#catalog-detail h1')).to_contain_text('customers')
        expect(page.locator('.detail-tab.active')).to_have_text('Details')
        expect(page.locator('#catalog-detail')).not_to_contain_text('Old orders document')

    def save_navigation():
        reset()
        expand()
        page.get_by_role('button', name='orders', exact=True).click()
        page.get_by_role('button', name='Docs', exact=True).click()
        page.get_by_role('button', name='Edit', exact=True).click()
        page.get_by_role('button', name='Save docs', exact=True).click()
        page.wait_for_function('() => Boolean(catalogFixture.pending.save)')
        page.get_by_role('button', name='customers', exact=True).click()
        expect(page.locator('#catalog-detail h1')).to_contain_text('customers')
        page.evaluate('catalogFixture.pending.save()')
        expect(page.locator('#catalog-detail h1')).to_contain_text('customers')
        expect(page.locator('.detail-tab.active')).to_have_text('Details')

    def save_failure():
        reset()
        expand()
        page.get_by_role('button', name='orders', exact=True).click()
        page.get_by_role('button', name='Docs', exact=True).click()
        page.get_by_role('button', name='Edit', exact=True).click()
        page.locator('.docs-editor textarea').fill('Keep this draft')
        page.evaluate('catalogFixture.saveError = true')
        page.get_by_role('button', name='Save docs', exact=True).click()
        expect(page.locator('.docs-editor .status')).to_contain_text('Network unavailable')
        expect(page.locator('.docs-editor textarea')).to_have_value('Keep this draft')

    def open_orders():
        expand()
        page.get_by_role('button', name='orders', exact=True).click()

    def table_permissions():
        reset()
        page.evaluate("""catalogFixture.details = {format:'iceberg',baseLocation:'s3://lake/orders',
          columns:[{name:'order_id',type:'bigint',nullable:false}]};
          catalogFixture.engines = [{id:'trino',granted:true,password:'private-password'},
            {id:'spark',granted:false,token:'private-token'}]""")
        open_orders()
        pane = page.locator('.detail-pane')
        expect(pane).to_contain_text('iceberg')
        expect(pane).to_contain_text('s3://lake/orders')
        expect(pane.locator('table.schema tbody td')).to_have_text(['order_id','bigint','no'])
        assert 'private-' not in page.content()
        page.get_by_role('button', name='Permissions', exact=True).click()
        expect(pane.locator('table.schema tbody td:first-child')).to_have_text(['trino','spark'])
        expect(pane.locator('table.schema .badge')).to_have_text(['granted','not granted'])
        assert 'private-' not in page.content()

    def search_menu():
        reset()
        page.add_style_tag(path=str(ROOT / 'crates/server/assets/app.css'))
        page.locator('#catalog-search').fill('orders')
        match = page.locator('.search-result')
        expect(match).to_have_count(1)
        expect(match).to_contain_text('lake / sales / orders')
        match.click()
        expect(page.locator('#catalog-detail h1')).to_contain_text('orders')
        rail = page.locator('#catalog-rail')
        expect(rail.get_by_role('button', name='orders', exact=True)).to_be_visible()
        width = page.locator('#catalog-detail').evaluate('el => el.clientWidth')
        page.locator('#catalog-menu').click()
        expect(rail).to_be_hidden()
        page.wait_for_function('w => document.querySelector("#catalog-detail").clientWidth > w', arg=width, timeout=2000)
        page.locator('#catalog-menu').click()
        expect(rail.get_by_role('button', name='orders', exact=True)).to_be_visible()
        expect(page.locator('#catalog-search')).to_have_value('orders')

    def versioned_docs(commit=None):
        reset(vendor=True)
        commit = commit or dict(oid='def456', message='Edit orders', author='Alice', date='today')
        page.evaluate('commit => Object.assign(catalogFixture, {versioned:true, commit})', commit)
        open_orders()
        page.get_by_role('button', name='Docs', exact=True).click()
        page.get_by_role('button', name='Edit', exact=True).click()
        markdown = '# Orders\n\n<script>window.unsafe = true</script>\n\n```mermaid\ngraph TD\nA-->B\n```'
        page.locator('.docs-editor textarea').fill(markdown)
        page.get_by_role('button', name='Save docs', exact=True).click()
        preview = page.locator('.docs-preview')
        expect(preview.locator('h1')).to_have_text('Orders')
        expect(preview.locator('.mermaid svg')).to_be_visible()
        expect(preview.locator('script')).to_have_count(0)
        assert not page.evaluate('window.unsafe')
        page.get_by_role('button', name='History', exact=True).click()
        expect(page.locator('.history-list li').first).to_contain_text(commit['message'])
        expect(page.locator('.history-list li').first).to_contain_text(f"{commit['author']} · {commit['date']} · {commit['oid'][:12]}")
        page.get_by_role('button', name='Earlier document', exact=True).click()
        expect(preview).to_have_text('Previous orders')
        expect(page.locator('.detail-pane')).to_contain_text('Read-only revision abc123')
        expect(page.get_by_role('button', name='Edit', exact=True)).to_have_count(0)
        expect(page.locator('.docs-editor')).to_be_hidden()

    def image_gallery(assets=None):
        reset()
        png = base64.b64decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=')
        page.route('**/api/catalog/asset?*name=diagram.png*', lambda route: route.fulfill(body=png, content_type='image/png'))
        page.evaluate('assets => catalogFixture.assets = assets', assets if assets is not None else [{'name':'diagram.png'}])
        open_orders()
        page.get_by_role('button', name='Docs', exact=True).click()
        gallery = page.locator('.asset-gallery')
        expect(gallery.locator('a')).to_have_count(1)
        image = gallery.locator('img')
        expect(image).to_have_attribute('alt', 'diagram.png')
        image.scroll_into_view_if_needed()
        image.evaluate('el => el.decode()')
        expect(image).to_be_visible()
        assert 'notes.txt' not in gallery.inner_html()

    def nested_expansion():
        reset()
        expect(page.locator('#catalog-rail .catalog-node .tree-label')).to_have_text(['lake'])
        page.evaluate('catalogFixture.nested = true')
        page.locator('.catalog-node > .tree-row .tree-toggle').click()
        expect(page.locator('.schema-node[data-name="sales"]')).to_be_visible()
        page.locator('.schema-node[data-name="sales"] > .tree-row .tree-toggle').click()
        expect(page.locator('.schema-node[data-name="sales.eu"]')).to_be_visible()
        expect(page.locator('.table-node')).to_have_count(1)
        page.locator('.schema-node[data-name="sales.eu"] > .tree-row .tree-toggle').click()
        expect(page.locator('.table-node')).to_have_count(2)
        expect(page.get_by_role('button', name='regional_orders', exact=True)).to_be_visible()

        empty = page.locator('.schema-node[data-name="empty"]')
        empty.locator('.tree-toggle').click()
        expect(empty).to_contain_text('Empty namespace.')
        expect(empty.locator('.tree-toggle')).to_have_count(0)
        page.get_by_role('button', name='regional_orders', exact=True).click()
        expect(page.locator('#catalog-detail h1')).to_contain_text('regional_orders')
        for tab in ('Details', 'Docs', 'History', 'Permissions'):
            expect(page.locator('.detail-tab', has_text=tab)).to_be_visible()

    def flat_deep_link():
        page.goto('http://aster.test/catalog?catalog=lake&namespace=sales&table=orders')
        page.evaluate(FIXTURE)
        page.add_script_tag(content=(ROOT / 'crates/server/assets/app.js').read_text())
        expect(page.locator('.schema-node[data-name="sales"]')).to_be_visible()
        expect(page.get_by_role('button', name='orders', exact=True)).to_be_visible()
        expect(page.locator('#catalog-detail h1')).to_contain_text('orders')

    def nested_deep_link():
        page.goto('http://aster.test/catalog?catalog=lake&namespace=' + NESTED_NAMESPACE + '&table=regional_orders')
        page.evaluate(FIXTURE)
        page.evaluate('catalogFixture.nested = true')
        page.add_script_tag(content=(ROOT / 'crates/server/assets/app.js').read_text())
        expect(page.locator('.schema-node[data-name="sales.eu"]')).to_be_visible()
        expect(page.get_by_role('button', name='regional_orders', exact=True)).to_be_visible()
        expect(page.locator('#catalog-detail h1')).to_contain_text('regional_orders')

    checks = (handoff, semantic_draft, analysis, field_rules, disclosure, retry,
              pending_disclosure, stale_error, stale_history, save_navigation, save_failure,
              nested_expansion, flat_deep_link, nested_deep_link, table_permissions,
              search_menu, versioned_docs, image_gallery)
    args = ()
    if len(sys.argv) > 1:
        _, case, payload = sys.argv
        checks = ({'versioned_docs': versioned_docs, 'image_gallery': image_gallery}[case],)
        args = (json.loads(payload),)
    for check in checks:
        try:
            check(*args)
            print('PASS', check.__name__)
        except AssertionError as error:
            failures.append(check.__name__)
            print('FAIL', check.__name__, str(error).splitlines()[0])
    browser.close()
    assert not failures, 'Failed catalog checks: ' + ', '.join(failures)
print(f'catalog-navigation-browser OK: {len(checks)} flows')
