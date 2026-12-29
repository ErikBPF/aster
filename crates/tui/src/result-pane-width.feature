@contract @native @flow-notebooks @capability-terminal-client @implementation-main.rs
Feature: Terminal results fit inside the pane borders

  Background:
    Given the terminal client is connected to a local Aster API fixture
    And "alice" is an editor with a grant on engine "trino-local"
    And the notebook "sales" exists with a cell "c1"

  @test-tests::terminal_truncates_inside_borders
  Scenario: A long value is truncated to the pane
    Given a cell returns a value wider than the result pane
    When "alice" runs the cell
    Then the rendered line ends with "…"
    And the rendered line is no wider than the pane

  @test-tests::truncates_long_lines_to_the_pane_width
  Scenario: Truncation counts display columns without splitting graphemes
    When a result line contains wide or combining characters
    Then the ellipsis fits inside the available columns
    And a zero-width pane displays nothing
