@contract @native @flow-catalogs @capability-declared-lineage @implementation-polaris_lineage.rs
Feature: Declared transformations for Polaris tables

  @test-polaris_declared_lineage
  Scenario: Trace a seeded aggregate back to its source field
    Given sales.orders_by_status groups sales.orders by orderstatus
    When I inspect either endpoint of the declared transformation
    Then only the exact catalog and namespace expose the direct relationship and field mapping
