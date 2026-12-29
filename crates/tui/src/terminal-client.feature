@contract @native @flow-notebooks @capability-terminal-client @module-main.rs
Feature: Terminal client over the aster JSON API

  Background:
    Given the terminal client is connected to a local Aster API fixture
    And "alice" is an editor with a grant on engine "trino-local"
    And the notebook "sales" exists with a cell "c1"

  @test-tests::terminal_lists_notebooks_and_engines
  Scenario: The notebook list is offered at start
    When "alice" starts the terminal client
    Then the client lists the notebook "sales"
    And the client lists engine "trino-local"

  @test-tests::terminal_opens_cells
  Scenario: Opening a notebook shows its cells
    When "alice" selects the notebook "sales"
    Then the cell pane shows "> c1"
    And the cell pane shows the cell SQL

  @test-tests::terminal_runs_selected_engine
  Scenario: A cell runs against the selected engine
    Given "alice" has selected engine "trino-local" for the cell
    When "alice" runs the cell
    Then the result pane shows the columns as a header row
    And the result pane shows one row per result row

  @test-tests::terminal_reports_query_failure
  Scenario: A failing query is reported, not hidden
    Given the engine answers with an error
    When "alice" runs the cell
    Then the status line shows the server error message

  @test-tests::terminal_shows_revision
  Scenario: Saving reports the revision
    When "alice" saves the notebook
    Then the status line shows "saved" and a revision prefix

  @test-tests::terminal_reports_viewer_denial
  Scenario: A viewer cannot spend a query
    Given "bob" is a viewer without a grant on engine "trino-local"
    When "bob" runs the cell
    Then the status line shows a 403 from the server
