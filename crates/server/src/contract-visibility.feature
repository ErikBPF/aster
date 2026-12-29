@contract @native @flow-catalogs @capability-file-contracts @module-lib.rs
Feature: Contract metadata requires an identified reader

  Background:
    Given the server loads ASTER_CONTRACTS_DIR with an explicit unprotected catalog binding

  @test-contract_api_omits_credentials
  Scenario: Contracts are visible over the API
    When "alice" requests /api/contracts
    Then the response contains a contract named "orders"
    And the response does not contain any credential

  @test-contract_api_refuses_anonymous_request
  Scenario: An unauthenticated caller sees no contracts
    When an unidentified caller requests /api/contracts
    Then the response is 403
