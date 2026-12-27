@contract @native @flow-service @capability-contract-hierarchy @module-behavior_map.rs
Feature: Contributors can trace behavior from its definition to a user journey

  @test-contract_owner
  Scenario: A contract has one adjacent owner
    Given a module contract beside its interface
    When a contributor names a missing, external or second definition
    Then the inventory refuses the contract

  @test-contract_levels
  Scenario: A substantial behavior connects purpose, promise and mechanics
    Given a module can describe a small promise alone
    When a contributor adds a component without its mechanics or mechanics without a module
    Then the inventory refuses the incomplete capability

  @test-contract_flow
  Scenario: A published binding belongs to the advertised journey
    Given a component, module and implementation share one journey
    When a member instead names a different or unknown journey
    Then the inventory rejects the disconnected capability
