@contract @native @e2e @flow-compute @capability-shared-iceberg @module-run.sh
Feature: Shared Polaris Iceberg table identity

  @test-catalog_iceberg
  Scenario: Prove shared Iceberg data after the Delta generic-table evaluation
    Given the Polaris Delta catalog, connected-engine data and denial checks completed successfully
    And Trino and Spark are connected to the same Polaris Iceberg catalog
    And a fixture table contains rows "1,alpha" and "2,beta"
    When the caller browses the table and reads it with each connected engine
    Then both engines return the same ordered fixture rows
    And the browsed table resolves to the same catalog table identity
