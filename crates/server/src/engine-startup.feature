@contract @flow-compute @capability-engine-startup @module-main.rs
Feature: Startup validates the configured engines
  Scenario: An unknown engine kind is refused at startup
    Given ASTER_ENGINES is "x;duckdb;http://localhost:1"
    When Aster starts
    Then startup fails naming the unknown engine kind
