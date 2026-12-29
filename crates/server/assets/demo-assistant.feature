@contract @native @fixture @flow-assistance @capability-demo-assistant @module-app.js
Feature: Review a skill-assisted demo query before execution

  @test-mock_assistant_skill_sql
  Scenario: Isolated mock assistant uses a selected skill before explicit query execution
    Given the isolated development mock assistant is enabled
    When a user selects the demo skill and requests an orders query
    Then the assistant receives versioned instructions and reference content
    And no query runs until the user inserts the suggestion and chooses Run
    And the mock engine returns synthetic rows
