@contract @native @flow-catalogs @capability-declared-lineage @module-catalog_analysis.rs
Feature: Caller-visible lineage
  @test-declared_lineage_requires_visible_peers_and_fields
  Scenario: Inspect a transformation without disclosing hidden dependencies
    Given a declared transformation references visible and hidden tables and fields
    When a caller requests lineage with a valid session
    Then only current fields on visible tables are disclosed
    And inaccessible declarations are indistinguishable from missing declarations
