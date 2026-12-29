@contract @native @flow-notebooks @capability-notebook-helper-preferences @module-state.rs
Feature: User preferences remain independent of the last opened notebook

  @test-state::tests::notebook_helpers_are_private_and_independent_of_last_opened_state
  Scenario: Helper selection belongs to each user and notebook
    Given Alice selects alpha for sales and beta for forecast
    And Bob selects beta for sales in his own state
    When Alice records forecast as her last notebook
    Then her sales helper remains alpha and Bob's remains beta
