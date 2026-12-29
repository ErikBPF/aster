@contract @native @flow-assistance @flow-catalogs @capability-contract-grounding @module-ai.rs
Feature: SQL text cannot select a contract for the assistant

  Background:
    Given Alice can ask a registered helper about SQL
    And the server has loaded a contract describing orders

  @test-naming_a_table_does_not_select_its_contract
  Scenario: Naming a table does not grant access to its contract
    When Alice asks about "SELECT * FROM orders" without an explicit contract selection
    Then the helper receives the SQL without the orders contract summary

  @test-unrelated_contracts_stay_out_of_prompts
  Scenario: A contract not named in the cell is not sent
    When Alice asks about "SELECT * FROM people"
    Then the helper receives the SQL without the orders contract summary
