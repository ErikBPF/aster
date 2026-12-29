"""Notebook editing, execution and context controls against a disposable server."""
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time
import urllib.request
from playwright.sync_api import expect, sync_playwright

def unused_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]

with tempfile.TemporaryDirectory(prefix="aster-legacy-engine-") as work:
    port = unused_port()
    base = f"http://127.0.0.1:{port}"
    env = {"PATH": os.environ["PATH"], "HOME": work}
    env.update(
        ASTER_BIND=f"127.0.0.1:{port}",
        ASTER_METRICS_BIND=f"127.0.0.1:{unused_port()}",
        ASTER_METADATA_STORE="memory",
        ASTER_STATE_STORE="memory",
        ASTER_CONVERSATION_STORE="memory",
        ASTER_IDP_KIND="none",
        ASTER_DEV_LOGIN="1",
        ASTER_NOTEBOOK_DIR=work + "/notebooks",
        ASTER_GRANTS="alice:mock-a,alice:mock-b,alice:trino-local",
        ASTER_ENGINES="mock-a;mock;local,mock-b;mock;local,trino-local;mock;local",
        ASTER_CATALOGS="mock;mock;local",
        ASTER_CATALOG_BINDINGS="mock;mock-a;mock;unprotected,mock;trino-local;mock;unprotected",
    )
    binary = Path(os.environ.get("ASTER_SERVER_BIN", "target/debug/aster-server")).resolve()
    with open(work + "/server.log", "w") as log:
        server = subprocess.Popen([str(binary)], env=env, cwd=work, stdout=log, stderr=log)
        try:
            for _ in range(100):
                try:
                    urllib.request.urlopen(base + "/healthz", timeout=1).close()
                    break
                except OSError:
                    time.sleep(0.1)
            else:
                raise AssertionError("disposable server did not start")
            with sync_playwright() as pw:
                browser = pw.chromium.launch(
                    executable_path=os.environ.get("ASTER_BROWSER_EXECUTABLE")
                )
                page = browser.new_page()
                page.goto(base + "/dev-login", wait_until="networkidle")
                created = page.request.put(
                    base + "/api/notebooks/legacy",
                    headers={"If-None-Match": "*"},
                    data={
                        "id": "legacy",
                        "title": "Legacy",
                        "cells": [
                            {"id": "c1", "sql": "SELECT 1", "engine": "mock-a"},
                            {"id": "c2", "sql": "SELECT 2", "engine": "mock-b"},
                        ],
                    },
                )
                assert created.ok, created.text()
                page.goto(base + "/notebooks/legacy", wait_until="networkidle")
                assert page.locator("#notebook-engine").input_value() == "__legacy"
                page.locator(".cell[data-id=c1] .editor").fill("SELECT 10")
                expect(page.locator("#status")).to_contain_text("autosaved")
                saved = page.request.get(base + "/api/notebooks/legacy")
                assert saved.ok, saved.text()
                notebook = saved.json()
                assert notebook["engine"] is None, notebook
                assert notebook["cells"][0]["engine"] == "mock-a", notebook
                assert notebook["cells"][1]["engine"] == "mock-b", notebook
                text = Path(work + "/notebooks/legacy.aster").read_text()
                assert "# engine:" not in text, text
                assert "engine=mock-a" in text and "engine=mock-b" in text, text
                assert notebook["cells"][0]["sql"] == "SELECT 10", notebook
                print("PASS legacy_engine_autosave")

                created = page.request.put(
                    base + "/api/notebooks/idle",
                    headers={"If-None-Match": "*"},
                    data={"id": "idle", "title": "Idle", "cells": [{"id": "c1", "sql": "SELECT 1"}]},
                )
                assert created.ok, created.text()
                page.goto(base + "/notebooks/idle", wait_until="networkidle")
                page.locator(".cell[data-id=c1] .editor").fill("SELECT 42")
                expect(page.locator("#status")).to_contain_text("autosaved")
                saved = page.request.get(base + "/api/notebooks/idle")
                assert saved.ok, saved.text()
                assert saved.json()["cells"][0]["sql"] == "SELECT 42"
                print("PASS idle_edit_autosaves")
                page.set_default_timeout(12000)
                errors, queries = [], []
                page.on("pageerror", lambda error: errors.append(str(error)))
                page.on("request", lambda req: queries.append(req.post_data_json)
                        if req.url == base + "/api/query" else None)

                def open_notebook(name, cells, **kwargs):
                    response = page.request.put(
                        base + "/api/notebooks/" + name,
                        headers={"If-None-Match": "*"},
                        data={"id": name, "title": name, "cells": cells, **kwargs},
                    )
                    assert response.ok, response.text()
                    page.goto(base + "/notebooks/" + name, wait_until="networkidle")
                    queries.clear()

                def button(label):
                    return page.get_by_role("button", name=label, exact=True)

                def rpc(method, notebook, cell):
                    response = page.request.post(
                        base + "/aster.v1.Aster/" + method,
                        headers={"connect-protocol-version": "1"},
                        data={"notebook": notebook, "cell": cell},
                    )
                    assert response.ok, response.text()
                    return response.json()

                context = {"catalog_context": "mock", "schema": "aster_demo"}
                cells = [{"id": "q" + str(i), "sql": "SELECT " + str(i), "metadata": {"note": str(i)}}
                         for i in range(1, 4)]
                open_notebook("controls", cells, engine="trino-local", context=context)
                compute = button("Compute: trino-local · mock · healthy")
                compute.click()
                expect(page.locator(".nb-bar #notebook-engine")).to_have_value("trino-local")
                expect(page.get_by_label("Notebook compute", exact=True).locator("option:checked")).to_have_count(1)
                expect(page.locator(".cell select[id*=engine], .cell select[class*=engine], .cell select[aria-label*=compute i]")).to_have_count(0)
                print("PASS notebook_compute_selector")
                expect(page.locator("#notebook-engine option").first).to_have_text("Default (unresolved)")
                compute.click()
                page.locator("#chat-toggle").click()
                page.locator("#chat-panel .chat-heading .model-choice").click()
                expect(page.locator("#chat-panel #helper")).to_be_visible()
                expect(page.locator("#chat-panel")).to_contain_text("Shared by notebook and cell assistants")
                assert not queries, queries
                print("PASS notebook_compute_scope")
                page.keyboard.press("Escape")
                page.locator("#chat-close").click()
                page.get_by_role("link", name="Manage models", exact=True).click()
                expect(page.get_by_role("tab", name="Models", exact=True)).to_have_attribute("aria-selected", "true")
                expect(page.locator("#personal-model-status")).to_contain_text("An administrator must grant permission")
                expect(button("Save personal model")).to_be_disabled()
                print("PASS notebook_manage_models")

                markdown = "%md\n# Notes\n\n```mermaid\ngraph TD\nA-->B\n```\n<script>window.bad = true</script>\n<img src=x onerror='window.bad=true'><iframe src='https://example.invalid'></iframe>"
                open_notebook("markdown", [{"id": "q1", "sql": markdown}], engine="mock-a", context=context)
                preview = page.locator(".md-preview")
                toggle = page.locator("[data-action=md-toggle]")
                toggle.click()
                toggle.click()
                expect(preview.locator("h1")).to_have_text("Notes")
                expect(preview.locator(".mermaid svg")).to_be_visible()
                expect(preview.locator("script, iframe, [onerror], [onclick]")).to_have_count(0)
                assert not page.evaluate("window.bad")
                print("PASS notebook_markdown_preview")
                toggle.click()
                page.locator(".cell .editor").fill("SELECT 42")
                page.locator(".page-head h1").click()
                expect(page.locator(".cell [data-action=run]")).to_be_visible()
                with page.expect_response("**/api/query") as run:
                    page.locator("[data-action=run-all]").click()
                assert run.value.ok and queries[-1]["cell"] == "q1" and queries[-1]["sql"] == "SELECT 42", queries
                assert not errors, errors
                print("PASS notebook_markdown_to_sql")

                before = rpc("FetchResult", "markdown", "q1")
                assert before["rowsJson"]
                button("Clear displayed output").click()
                expect(page.locator(".cell .out table")).to_have_count(0)
                assert rpc("FetchResult", "markdown", "q1") == before
                sent = []
                page.on("request", lambda req: sent.append(req.url) if req.url.endswith("/SendMessage") else None)
                page.locator("#chat-toggle").click()
                for kind in ("query", "result"):
                    page.locator("#chat-panel").get_by_role("button", name="Attach", exact=True).click()
                    page.locator("#chat-cell").select_option("q1")
                    page.locator("#chat-fetch-" + kind).click()
                    expect(page.locator("#chat-cell")).to_be_hidden()
                attachment = page.locator("#chat-context").input_value()
                assert "SELECT 42" in attachment and all(row in attachment for row in before["rowsJson"]), attachment
                assert not sent, sent
                print("PASS notebook_attach_exchange")

                open_notebook("commands", cells, engine="mock-a", context=context)
                editor = page.locator(".cell .editor").first
                palette = page.get_by_role("dialog", name="Notebook commands")
                for keyboard in (True, False):
                    if keyboard:
                        editor.focus()
                        page.keyboard.press("Control+Shift+P")
                    else:
                        button("Notebook actions").click()
                        button("Find action").click()
                    for query, label in [("duplicate", "Duplicate selected cells"), ("outline", "Notebook outline"),
                                         ("replace", "Find and replace"), ("revision", "Revision history")]:
                        palette.get_by_label("Search commands").fill(query)
                        expect(palette.get_by_role("button", name=label)).to_be_visible()
                        expect(palette.locator(".command-entry:visible")).to_have_count(1)
                    page.keyboard.press("Escape")
                    expect(palette).to_have_count(0)
                    expect(editor if keyboard else button("Notebook actions")).to_be_focused()
                print("PASS notebook_command_search")

                toolbar = page.get_by_role("toolbar", name="Selected cells")
                editor.focus()
                page.keyboard.press("Escape")
                page.keyboard.press("Shift+ArrowDown")
                expect(toolbar).to_contain_text("2 cells selected")
                button("Run selected cells").click()
                page.wait_for_function("!notebookQueue")
                assert [q["cell"] for q in queries] == ["q1", "q2"], queries
                with page.expect_response("**/api/query"):
                    page.locator(".cell[data-id=q3] [data-action=run]").click()
                assert [q["cell"] for q in queries] == ["q1", "q2", "q3"], queries
                page.locator(".cell[data-id=q1] .cell-select").check()
                page.locator(".cell[data-id=q2] .cell-select").click(modifiers=["Shift"])
                expect(toolbar).to_contain_text("2 cells selected")

                def snapshot():
                    return page.locator(".cell").evaluate_all(
                        "cs => cs.map(c => [c.dataset.id,c.querySelector('.editor').value,c.metadata])")

                original = snapshot()
                session = rpc("NewConversation", "commands", "q1")["id"]

                def sessions(cell):
                    return [record["id"] for record in rpc("ListConversations", "commands", cell).get("sessions", [])]

                assert sessions("q1") == [session]

                def operation(label):
                    page.keyboard.press("Control+Shift+P")
                    palette.get_by_role("button", name=label, exact=True).click()

                for action in ("Move selected cells down", "Duplicate selected cells", "Delete selected cells"):
                    button(action).click()
                    changed = snapshot()
                    if action.startswith("Move"):
                        assert changed == original[2:] + original[:2], changed
                    elif action.startswith("Duplicate"):
                        assert changed[:2] + changed[4:] == original and len(changed) == 5
                        assert [c[1:] for c in changed[2:4]] == [c[1:] for c in original[:2]]
                        assert len({c[0] for c in changed}) == 5
                    else:
                        assert changed == original[2:]
                    operation("Undo cell operation")
                    assert snapshot() == original
                    operation("Redo cell operation")
                    assert snapshot() == changed
                    assert sessions("q1") == [session]
                    if action.startswith("Duplicate"):
                        for cell, _, _ in changed[2:4]:
                            assert not sessions(cell)
                    operation("Undo cell operation")
                print("PASS notebook_recover_operations")
                button("Clear selection").click()
                expect(toolbar).to_be_hidden()
                expect(page.locator(".cell.selected")).to_have_count(0)
                print("PASS notebook_selection_actions")

                mixed = [{"id":"q1","sql":"SELECT 1","metadata":dict(context, note="first")},
                         {"id":"q2","sql":"SELECT 2","metadata":{"catalog_context":"mock","schema":"aster_raw","note":"second"}}]
                open_notebook("mixed", mixed, engine="mock-a")
                editor.fill("SELECT 11")
                expect(page.locator("#status")).to_contain_text("autosaved")
                saved = page.request.get(base + "/api/notebooks/mixed").json()
                assert [c["metadata"] for c in saved["cells"]] == [c["metadata"] for c in mixed], saved
                page.locator(".cell [data-action=run]").first.click()
                expect(page.locator(".out").first).to_contain_text("Select a notebook data context")
                assert not queries
                page.locator("#notebook-data .cell-data").click()
                page.locator(".catalog-context").select_option("mock")
                page.locator(".query-schema").select_option("aster_demo")
                page.keyboard.press("Escape")
                page.locator("[data-action=run-all]").click()
                page.wait_for_function("!notebookQueue")
                assert [q["cell"] for q in queries] == ["q1", "q2"], queries
                assert all(q["catalog_context"] == "mock" and q["schema"] == "aster_demo" for q in queries)
                saved = page.request.get(base + "/api/notebooks/mixed").json()
                assert saved["context"] == context and [c["metadata"] for c in saved["cells"]] == [{"note":"first"},{"note":"second"}], saved
                print("PASS notebook_choose_mixed_context")
                # Return the persisted preference and the registry after deletion.
                sent = []
                page.route("**/api/llm", lambda route: route.fulfill(json=[{"id": "cloud", "model": "other"}]))
                page.route("**/api/notebooks/controls/helper", lambda route: route.fulfill(json={"helper": "lab-qwen"}))
                page.on("request", lambda req: sent.append(req.url) if req.url == base + "/api/ai" else None)
                document = Path(work + "/notebooks/controls.aster")
                before = document.read_bytes()
                page.goto(base + "/notebooks/controls", wait_until="networkidle")
                expect(page.locator("#helper option:checked")).to_have_text("lab-qwen (unavailable)")
                expect(page.locator("#helper option[value=cloud]")).to_be_enabled()
                page.locator(".cell .sql-completion").first.click()
                expect(page.locator(".sql-review")).to_contain_text("Choose compute")
                assert not sent and document.read_bytes() == before
                print("PASS notebook_deleted_selection")
                browser.close()
        finally:
            server.terminate()
            server.wait(timeout=10)
print("legacy-engine-browser OK")
