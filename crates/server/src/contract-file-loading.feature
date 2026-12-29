@contract @native @flow-catalogs @capability-file-contracts @implementation-contracts.rs
Feature: The loader skips malformed and unrelated files

  Background:
    Given the server loads ASTER_CONTRACTS_DIR with an explicit unprotected catalog binding

  @test-broken_contract_warns_and_preserves_valid_files
  Scenario: A malformed contract is skipped without stopping the server
    Given a contract file "broken.json" that is not valid JSON
    When the server starts
    Then the server logs a warning naming "broken.json"
    And the server still serves the remaining contracts

  @test-contract_loader_ignores_unrelated_extensions
  Scenario: A non-contract file is ignored
    Given a contract directory containing "notes.txt"
    When the server starts
    Then no contract is loaded from it
