@contract @native @flow-catalogs @capability-catalog-admission @module-catalog_inventory.rs
Feature: Discover tables independently of contract coverage

  @test-catalog_inventory::tests::protected_inventory_includes_uncontracted_tables
  Scenario: Protected inventory follows caller browse independently of contracts
    Given a compiled contract bundle and a protected Polaris catalog
    When a caller lists a namespace
    Then the catalog supplies the inventory even for tables without contracts
