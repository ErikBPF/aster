"""Build an offline, searchable view of the verified Markdown inventory."""
from html import escape
from pathlib import Path
import re

root = Path(__file__).resolve().parents[1]
index = (root / "docs/behavior-index.md").read_text()
features = []
for line in index.splitlines():
    if ".feature](" not in line:
        continue
    flows, lane, owner, link, count = line.strip("| ").split(" | ")
    path = link.split("(../")[1].removesuffix(")")
    if not re.fullmatch(r"(?:(?:crates/[\w-]+|features|docker|tests/e2e|charts/aster|terraform/access-policy)/(?:[\w-]+/)*)?[\w-]+[.]feature", path, re.I):
        raise ValueError("Unexpected feature path")
    if (root / path).resolve() != root / path:
        raise ValueError("Unexpected feature path")
    source = (root / path).read_text()
    title = re.search(r"^Feature: *(.*)$", source, re.M).group(1)
    features.append((flows, lane, owner, title, path, source, int(count)))
if not features:
    raise SystemExit("Empty behavior index")

page = """<!doctype html>
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Aster · Behavior explorer</title>
<style>
*{box-sizing:border-box}body{margin:0;background:#f5f6f2;color:#142d35;font:16px/1.5 system-ui}
main{max-width:1120px;margin:auto;padding:5vw 4vw}header{background:#10343d;color:white;padding:30px;border-radius:18px}
h1{font-size:clamp(26px,5vw,44px);letter-spacing:-.04em;margin:6px 0 14px}header small{color:#87e4ca;letter-spacing:.15em;font-weight:700}
header p{color:#d9e7e5;max-width:70ch}button,input,select{font:inherit;border:1px solid #a9bfbe;padding:9px 14px;border-radius:8px;background:white;color:inherit}
button,summary,select{cursor:pointer}button:hover{background:#deede9}button[aria-pressed=true]{background:#125f57;color:white}
nav,section{display:flex;gap:8px;flex-wrap:wrap;margin:22px 0}section input{flex:1;min-width:180px}
summary{padding:16px 10px}summary b{display:inline-block;min-width:98px;font-size:14px;color:#235a66}
details{border-bottom:1px solid #cbd7d6;background:white}details[open]{box-shadow:inset 4px 0 #188171}
summary span{float:right;font-size:14px;padding:1px 8px;background:#e0ebf5;border-radius:6px}
[data-lane=draft] span{background:#f9e8d5;color:#723605}[data-lane=journey] span,[data-lane=module] span{background:#daf3e8;color:#095247}
pre{white-space:pre-wrap;overflow-wrap:anywhere;padding:0 22px 22px;font:14px/1.6 monospace}code{color:#486570;overflow-wrap:anywhere}
output{display:block;font-weight:bold;margin:14px 0}#route{padding:14px;background:#e0eee9;border-radius:10px}
@media(max-width:650px){summary span{float:none;display:inline-block}summary b{display:block}header{padding:20px}}
</style>
<main><header><small>ASTER &nbsp; / &nbsp; ARCHITECTURE</small><h1>Follow a user journey</h1>
<p>Choose a flow to trace its route through Aster. Expand any feature to read the original Gherkin.
Green labels identify Cucumber bindings. Blue labels use separate tests. Amber marks draft scenarios. Counts describe the contracts. Check the test run for pass and failure counts.</p></header>
<nav aria-label="Journey"></nav><div id="route"></div>
<section><input type="search" aria-label="Search behaviors" placeholder="Find a rule, scenario or step…">
<select id="owner" aria-label="Module"><option value="">All modules</option></select>
<select id="lane" aria-label="Test lane"><option value="">All lanes</option></select></section>
<output aria-live="polite"></output>
"""
for flows, lane, owner, title, path, source, count in sorted(features, key=lambda row: row[1] != "journey"):
    page += f'''<details data-flow="{escape(flows)}" data-owner="{escape(owner)}" data-lane="{escape(lane)}" data-count="{count}">
<summary><b>{escape(owner)}</b><span>{escape(lane)} · {count}</span> {escape(title)}</summary>
<pre><code>{escape(path)}  /  {escape(flows)}</code>\n\n{escape(source)}</pre></details>'''
page += """</main><script>
const rows = [...document.querySelectorAll('details')], search = document.querySelector('input');
const routes = {
  All: 'Web and TUI → Server → Core rules and adapter ports. The controller probes adapters independently and updates PostgreSQL.',
  Compute: 'Editor → HTTP discovery → Core grant → Connect query → Engine → Audit. The backend enforces data access.',
  Notebooks: 'Editor → Connect save → Core notebook format → Git → HTTP read. A viewer cannot overwrite the saved cells.',
  Catalogs: 'Browser → Server → Catalog adapter → Table metadata → Core semantic model → ODCS document.',
  Assistance: 'Notebook prompt → Server → Admitted contract and catalog context → AI helper. Unbound catalogs stay untouched.',
  Service: 'Mounted router → Health or login → Session and access checks. Controller health and audit retention run independently.'
};
let flow = 'All';
const filters = ['owner','lane'].map(id => document.getElementById(id));
function update(){
  let files=0, cases=0;
  for(const row of rows){
    row.hidden = !(flow==='All'||row.dataset.flow.split(', ').includes(flow.toLowerCase())) ||
      filters.some(f=>f.value && row.dataset[f.id]!==f.value) ||
      !row.textContent.toLowerCase().includes(search.value.trim().toLowerCase());
    if(!row.hidden){files++; cases+=Number(row.dataset.count)}
  }
  document.querySelector('output').textContent = files+(files===1?' feature':' features')+' · '+cases+(cases===1?' case':' cases');
  document.querySelector('#route').textContent = routes[flow];
  for(const button of document.querySelectorAll('button'))button.setAttribute('aria-pressed',button.textContent===flow);
}
for(const name of Object.keys(routes)){
  const button=document.createElement('button');button.textContent=name;
  button.onclick=()=>{flow=name;update()};document.querySelector('nav').append(button)
}
for(const f of filters){
  for(const key of [...new Set(rows.map(r=>r.dataset[f.id]))].sort())f.add(new Option(key,key));
  f.onchange=update;
}
search.oninput=update;update();
</script></html>"""
out = root / "dist/aster-behavior.html"
out.parent.mkdir(exist_ok=True)
out.write_text(page)
print(out)
