@contract @flow-service @flow-compute @capability-engine-inventory @module-lib.rs
Feature: The engine inventory exposes granted routing information
  Scenario: The engine list exposes the routing group
    When the engine inventory is requested
    Then each engine reports id, kind, endpoint, routing group and health
