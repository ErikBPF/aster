@contract @native @flow-catalogs @capability-catalog-admission @implementation-contract_reads.rs
Feature: Limit ODCS disclosure to browsable objects

  @test-contract_reads::tests::protected_projection_hides_unlisted_objects
  Scenario: Partial Polaris browse shows only a contract header
    Given the contract describes two tables
    When only one table is browsable by the caller
    Then the declared header contains the contract ID and version
    And the schema and original source are absent
