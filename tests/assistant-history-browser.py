"""Drive real notebook history and cell controls against the disposable AI fixture."""
from playwright.sync_api import expect


def check(page, rpc):
    rpc('SendMessage', {'notebook': 'sales', 'cell': 'q1', 'helper': 'personal/go',
                        'expectedRevision': '0', 'prompt': 'Earlier q1 question'})
    page.reload()
    page.evaluate("""() => {
        autosaveBlocked = true;
        const cell = cellTemplate('q1', 'SELECT orderkey FROM orders');
        cellsRoot.replaceChildren(cell);
        currentCell = cell;
        selectCell(cell);
    }""")
    cell = page.locator('.cell[data-id="q1"]')
    editor = cell.locator('.editor')
    panel = cell.locator('.cell-chat')
    expect(panel).to_be_hidden()
    action = cell.locator('[data-action=ai]')
    action.click()
    expect(panel).to_be_visible()
    expect(editor).to_be_visible()
    assert cell.evaluate("""cell => {
        const chat = cell.querySelector('.cell-chat').getBoundingClientRect();
        const editor = cell.querySelector('.editor').getBoundingClientRect();
        return editor.right <= chat.left && editor.top < chat.bottom &&
            chat.top < editor.bottom && chat.width <= cell.getBoundingClientRect().width * .30;
    }""")
    history = panel.locator('.cell-chat-history')
    expect(history).to_contain_text('Earlier q1 question')
    panel.get_by_role('button', name='Start a new cell session', exact=True).click()
    tabs = panel.locator('.cell-chat-sessions [role=tab]')
    expect(tabs).to_have_count(2)
    expect(tabs.first).to_have_attribute('aria-selected', 'true')
    expect(history.locator('.chat-message')).to_have_count(0)
    tabs.last.click()
    expect(history).to_contain_text('Earlier q1 question')
    print('PASS cell_session_history')
    action.click()
    expect(panel).to_be_hidden()
    print('PASS inline_cell_chat')

    page.evaluate("() => { cellsRoot.appendChild(cellTemplate('q2', 'SELECT untouched')); }")
    second = page.locator('.cell[data-id=q2] .editor')
    second.focus()
    requests = []
    page.on('request', lambda request: requests.append(request.url)
            if request.url.endswith(('/api/query', '/SendMessage')) else None)
    page.locator('#chat-toggle').click()
    chat = page.locator('#chat-panel')
    expect(chat).to_be_visible()
    expect(page.locator('#helper')).to_have_value('personal/go')
    expand = page.locator('#chat-expand')
    for pressed in ['true', 'false']:
        expand.press('Enter')
        expect(expand).to_have_attribute('aria-pressed', pressed)
    with page.expect_response('**/aster.v1.Aster/NewConversation') as created:
        chat.get_by_role('button', name='Start a new session', exact=True).click()
    page.wait_for_function('id => activeChatSession === id', arg=created.value.json()['id'])
    prompt = page.locator('#chat-prompt')
    send = page.locator('#chat-send')
    status = page.locator('#chat-status')
    expect(status).to_have_text('New session.')
    expect(send).to_be_enabled()
    page.wait_for_function('chatPanel.skillPicker?.ready && chatPanel.skillPicker.defaultsReady && activeChatSession')
    prompt.fill('Suggest inert SQL')
    prompt.press('Control+Enter')
    expect(status).to_have_text('Saved.')
    expect(chat.locator('.chat-message')).to_have_count(2)
    expect(chat.locator('.assistant')).to_contain_text('window.chatInjected')
    expect(chat.locator('script')).to_have_count(0)
    assert page.evaluate('window.chatInjected') is None
    expect(editor).to_have_value('SELECT orderkey FROM orders')
    chat.get_by_role('button', name='Replace cell SQL', exact=True).click()
    expect(second).to_have_value('SELECT 42 AS answer')
    expect(editor).to_have_value('SELECT orderkey FROM orders')
    assert len(requests) == 1 and requests[0].endswith('/SendMessage')
    print('PASS focused_cell_reply')
    print('PASS inert_keyboard_chat')

    scope = {'notebook': 'sales', 'session': page.evaluate('activeChatSession')}
    saved = rpc('GetConversation', scope)
    prompt.fill('Fail this reply')
    with page.expect_response('**/aster.v1.Aster/SendMessage') as failed:
        send.click()
    assert failed.value.status == 400  # The fixture returned no message choices.
    expect(status).to_contain_text('Your draft is unchanged')
    expect(send).to_be_enabled()
    expect(prompt).to_have_value('Fail this reply')
    assert rpc('GetConversation', scope) == saved
    print('PASS failed_chat_retains_draft')

    # The second client wins the same revision while the browser still has a draft.
    other = rpc('SendMessage', {**scope, 'expectedRevision': saved['revision'],
        'helper': 'personal/go', 'prompt': 'Other client committed'})
    prompt.fill('Retry only on request')
    with page.expect_response('**/aster.v1.Aster/SendMessage') as conflict:
        send.click()
    assert conflict.value.status == 409
    expect(chat.locator('#chat-history')).to_contain_text('Other client committed')
    expect(send).to_be_enabled()
    expect(prompt).to_have_value('Retry only on request')
    assert rpc('GetConversation', scope) == other
    assert len(requests) == 3
    send.click()
    expect(status).to_have_text('Saved.')
    expect(chat.locator('.chat-message')).to_have_count(6)
    assert len(requests) == 4
    print('PASS overlapping_chat_requires_resend')
