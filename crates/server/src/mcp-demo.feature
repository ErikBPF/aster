@contract @native @fixture @flow-assistance @capability-mcp-demo @module-mcp.rs
Feature: Confirm a simulated action in the isolated Donsetch demo

  @test-donsetch_confirmation
  Scenario: Donsetch provides a disposable demonstration
    Given isolated development mode explicitly enables the Donsetch mock endpoint
    When Alice confirms its simulated note action
    Then the result identifies itself as a mock receipt
    And no external system is changed
