@contract @native @flow-compute
# Adapter test in src/lib.rs::preview_bounds
Feature: Bounded preview on explicitly supported engines
  @test-tests::preview_bounds
  Scenario: Restrict sample reads
    When a verified Trino preview is prepared
    Then the session limits scan bytes and runtime
    And unprotected Trino cannot serve previews
