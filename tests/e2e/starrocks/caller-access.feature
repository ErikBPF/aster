@contract @native @e2e @flow-compute @capability-starrocks-passthrough @module-run.sh
Feature: Polaris permissions follow the caller through StarRocks

  @test-starrocks_query
  Scenario: Compute access does not grant a table read
    Given Alice and Bob can both use StarRocks
    And only Alice has Polaris data access to orders and customer
    When both query the same sales tables through Aster
    Then Alice reads rows and Bob cannot read either table

  @test-starrocks_contract
  Scenario: Show a partially browsable contract without its tables
    Given Aster loaded the pinned sales contract from private object storage
    And Alice can browse both tables and Bob can browse only orders
    When they list and open the sales contract
    Then Alice sees the full contract and Bob sees only the contract header
    And Bob receives neither table definitions nor the original document

  @test-starrocks_revoke
  Scenario: Remove contract visibility when the last browse grant is revoked
    Given Bob has already opened the sales contract
    When Polaris removes Bob's catalog role
    Then Bob cannot list or reopen the contract by its previous reference
    And Alice still sees the full contract
