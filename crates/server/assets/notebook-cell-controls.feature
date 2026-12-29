@contract @native @flow-notebooks @capability-notebook-cell-controls @module-app.js
Feature: Notebook cell controls, context and Markdown

  @test-notebook_markdown_preview
  Scenario: Markdown cells render inertly with Mermaid
    Given a Markdown cell containing a heading and a mermaid fenced block
    When Alice leaves edit mode
    Then the heading renders as a heading
    And the Mermaid block renders as a diagram
    And no script, event handler or remote iframe is present

  @test-notebook_attach_exchange
  Scenario: Fetch controls attach exchange material
    Given a notebook with cell q1 whose SQL and last result are recorded
    When Alice presses Fetch query and Fetch result in notebook chat
    Then the composer context contains q1's SQL and result rows
    And sending is still an explicit action

  @test-notebook_compute_selector
  Scenario: The notebook engine applies to every cell
    Given a notebook engine of trino-local
    When Alice opens the notebook
    Then the toolbar shows one engine selector
    And no cell shows its own engine selector

  @test-notebook_compute_scope
  Scenario: Compute and model controls retain their scopes
    Given Alice opens a notebook
    Then Compute shows its selected target and reported health
    And an unresolved default is labeled explicitly
    And the assistant header offers the notebook-wide AI model choice
    And opening these controls does not run queries

  @test-notebook_choose_mixed_context
  Scenario: Legacy mixed cell contexts require an explicit notebook choice
    Given SQL cells have different legacy catalog or schema values
    When Alice edits SQL without selecting notebook context
    Then the legacy cell metadata remains intact
    And running asks for an explicit notebook data context
    When Alice selects a notebook catalog and schema
    Then all SQL cells use that saved pair
    And unrelated cell metadata remains intact

  @test-notebook_manage_models
  Scenario: Models remain directly manageable from notebooks
    Given Alice opens a notebook
    When Alice follows Manage models
    Then the Models tab opens with registration controls governed by her permissions

  @test-notebook_markdown_to_sql
  Scenario: Saved Markdown becomes runnable SQL when its marker is removed
    Given Alice reopens a saved Markdown cell
    When Alice edits it to SQL without the percent-md marker
    And Alice leaves the editor
    Then the SQL Run button is visible
    And Run all can reach the cell without a browser error

  @test-notebook_recover_operations
  Scenario: Cell operations are recoverable
    Given Alice selected two cells with source and metadata
    When Alice duplicates, moves or deletes the selected cells
    Then Undo restores their previous order and identities
    And Redo reapplies the operation without duplicating assistant sessions

  @test-notebook_command_search
  Scenario: Notebook commands keep secondary controls out of the toolbar
    When Alice opens Notebook commands using its button or keyboard shortcut
    Then Alice can search for editing, outline, source search and revision actions
    And closing the dialog restores keyboard focus

  @test-notebook_selection_actions
  Scenario: Selection exposes contextual actions
    Given Alice selects two cells with the mouse or keyboard
    Then a selection toolbar displays the selected count
    And Run, move, duplicate, delete and clear actions target that selection
    And per-cell buttons continue to target their own cell

  @test-notebook_deleted_selection
  Scenario: A deleted selection remains visible until replaced
    Given the saved helper is missing from the available models
    When Alice opens her notebook with another model available
    Then the missing helper is labeled unavailable
    And completing SQL makes no generation request
    And viewing the selection leaves the saved notebook unchanged
