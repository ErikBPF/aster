@contract @native @flow-notebooks @capability-notebook-editing @module-app.js
Feature: Notebook editing

  @test-notebook_browser::insert_between_cells
  Scenario: Single-click SQL insertion between cells
    Given a notebook with two SQL cells
    When Alice presses the Cell control below it
    Then a new SQL cell follows exactly that cell
    When Alice starts it with the percent-md marker and leaves the editor
    Then that cell renders Markdown
    And the notebook toolbar has no duplicate creation control

  @test-notebook_browser::append_sql_cell
  Scenario: Add cell below all cells
    Given a notebook with several cells
    When Alice presses Add cell below the cell list
    Then a new SQL cell is appended after the last cell

  @test-notebook_browser::retain_data_context
  Scenario: Notebook data context is disclosed without changing it
    Given a notebook with a selected catalog and schema
    When Alice opens Data and searches catalogs or schemas
    Then the selection stays unchanged until Alice selects an option
    And full namespace paths remain visible
    When Alice explicitly changes the catalog
    Then the schema clears with visible feedback

  @test-notebook_browser::secondary_cell_actions
  Scenario: Secondary cell actions are in an accessible menu
    Given Alice opens a cell's actions
    Then its identifier and delete are available
    And move up and move down remain visible without opening the menu
    And Run and AI remain directly available for SQL cells

  @test-notebook_browser::preview_before_replace
  Scenario: Source replacement requires a current preview
    Given Alice previews a literal replacement in notebook source
    When the source changes before she applies it
    Then replacement is refused until she previews again
    And an applied replacement can be undone

  @test-notebook_browser::export_displayed_rows
  Scenario: Export describes only the displayed result
    Given a query result is truncated
    When Alice downloads displayed rows as CSV
    Then the download indicates truncation and escapes quotes and newlines
    And formula-shaped text is protected from spreadsheet execution
    And clearing displayed output does not delete stored exchanges

  @test-notebook_browser::restore_conflict
  Scenario: History restores through an explicit conflict boundary
    Given Alice previews a previous authorized notebook revision
    When another edit changes the current notebook before restore
    Then restore is refused without refreshing or retrying its precondition
    And historical metadata and notebook context remain available in the preview

  @test-notebook_browser::keyboard_mode
  Scenario: Keyboard cell navigation stays separate from text editing
    Given Alice is editing a cell with autocomplete closed
    When she presses Escape
    Then the cell has navigation focus
    And arrows select cells and Shift arrows extend the selection
    When she presses Enter
    Then only the active cell is selected and its editor receives focus
    And typing letters in editors, assistant inputs or dialogs never inserts or deletes cells

  @test-notebook_browser::keyboard_execution
  Scenario: Keyboard execution and insertion use the active selection
    Given Alice has a selected range in navigation mode
    When she presses Control Enter
    Then selected SQL cells run in document order through the existing queue
    When she presses Shift Enter
    Then the range runs and focus advances beyond it
    And A and B insert SQL cells above and below only in navigation mode

  @test-notebook_browser::shortcut_discovery
  Scenario: Shortcut discovery does not require a command button
    Then notebook overflow exposes Find action
    And shortcut help is reachable by button and question mark in navigation
    And repeated action keys do not create repeated mutations

  @test-notebook_browser::transfer_sql
  Scenario: Assistant queries transfer independently without execution
    Given a reply contains multiple fenced SQL blocks
    When I send one query to an explicit cell destination
    Then only that query replaces the destination SQL with Undo available
    And no query executes before I choose Run

  @test-notebook_browser::transfer_changed_destination
  Scenario: Assistant transfer preserves changed or missing destinations
    Given a reply offers a destination cell
    When that cell is deleted, moved or changes type
    Then transfer refuses a deleted target and requires review of a moved or changed target
    And a Markdown destination keeps its content beside a new SQL cell

  @test-legacy_engine_autosave
  Scenario: Legacy per-cell engines survive autosave
    Given a notebook with no notebook engine and two cells pinned to different engines
    When Alice edits one cell and autosave runs
    Then the saved document keeps both per-cell engine markers
    And it does not add a notebook engine header

  @test-idle_edit_autosaves
  Scenario: Edits autosave after a short idle
    Given a notebook with one cell
    When Alice edits the cell and stops typing
    Then the notebook saves without pressing Save
    And the status line reports the autosave
