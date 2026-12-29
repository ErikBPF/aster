@contract @native @flow-assistance @capability-conversation-controls @module-app.js
Feature: Review notebook and cell replies before taking action

  @test-notebook_browser::inline_cell_chat
  Scenario: The cell AI action opens an inline conversation panel
    Given a notebook with a cell "q1" whose SQL is "SELECT orderkey FROM orders"
    When Alice presses the AI action on cell "q1"
    Then the cell body shows the editor and the cell conversation side by side
    And the cell conversation occupies at most 30 percent of the cell width
    When Alice presses the AI action again
    Then the cell conversation is hidden

  @test-notebook_browser::inert_keyboard_chat
  Scenario: The sidebar is expandable and replies are inert
    When Alice opens, expands and collapses the notebook chat sidebar
    Then she can read history and send a question using the keyboard
    And neither SQL nor model-supplied HTML executes automatically
    And cell SQL changes only after an explicit insertion action

  @test-notebook_browser::failed_chat_retains_draft
  Scenario: A failed reply does not corrupt history
    Given Alice has a completed exchange
    When the helper fails or conversation storage refuses the write
    Then no incomplete exchange is saved
    And the composer retains the unsent draft

  @test-notebook_browser::overlapping_chat_requires_resend
  Scenario: Overlapping sends do not overwrite history
    Given two clients have the same saved conversation revision
    When both send a message
    Then at most one exchange commits at that revision
    And the other receives a conflict and reloads saved history
    And resubmission requires an explicit user action

  @test-notebook_browser::notebook_session_history
  Scenario: Notebook session tabs show the latest session by default
    Given a notebook with two saved notebook sessions
    When Alice opens the notebook chat
    Then the newest session tab is active
    And every older tab shows a short phrase and a date
    And the new-session action is part of the tab strip

  @test-notebook_browser::cell_session_history
  Scenario: Alice starts and selects cell sessions
    Given a notebook with a cell q1
    When Alice opens the cell assistant and starts a new session
    Then a new q1 tab is active
    And selecting an older q1 tab loads its messages

  @test-notebook_browser::focused_cell_reply
  Scenario: A notebook reply can fill the current cell
    Given the notebook assistant replied with a fenced SQL block
    And Alice last focused cell q2
    When Alice confirms Replace cell SQL for q2
    Then q2's editor holds the suggested SQL
    And the SQL has not run

  @test-notebook_browser::delete_session_preserves_notebook
  Scenario: Deleting a session preserves the notebook
    Given Alice has multiple private notebook or cell sessions
    When Alice confirms deleting a selected session
    Then that exact session and its messages are removed
    And another session is selected when available
    And deleting the last session leaves an empty draft until Alice sends or starts a session
    And cancelling deletion leaves history and the current draft unchanged
