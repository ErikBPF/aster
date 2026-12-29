@contract @native @flow-notebooks @capability-helper-selection @module-ai.rs
Feature: Helper selection

  @test-legacy_choice_migrates_once_without_changing_other_notebooks
  Scenario: A legacy last-notebook helper migrates once
    Given alice's legacy working state names notebook "sales" and helper "alpha"
    When alice opens notebook "sales"
    Then the scoped selection is "alpha"
    And a later legacy state write naming another helper does not replace it

  @test-simultaneous_notebook_choices_remain_distinct
  Scenario: Different notebook selections do not overwrite one another
    Given alice has notebooks "sales" and "forecast"
    When two tabs concurrently select different helpers for those notebooks
    Then each notebook retains its own selected helper

  @test-helper_choice_is_private_to_subject_and_notebook_across_rest_and_connect
  Scenario: Selection changes and deletion preserve private notebook preferences
    Given Alice owns sales and forecast and Bob owns bob-sales
    When Alice changes the forecast helper through Connect
    Then the REST API keeps the sales choice and Bob's choice unchanged
    And deleting Alice's selected helper preserves its name in her preference
