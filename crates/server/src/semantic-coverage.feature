@contract @native @flow-catalogs @capability-semantic-coverage @module-catalog_inventory.rs
Feature: See where an admitted contract declares field semantics

  @test-inventory_identifies_annotated_fields
  Scenario: One entry has independent physical contract and semantic facets
    Given an authorized inventory entry has verified physical catalog evidence
    And the entry has an explicitly associated contract admitted to the caller's team
    And that contract declares semantic meaning for only one of its fields
    When the caller inspects the entry in the unified catalog view
    Then physical presence and contract coverage are shown together
    And semantic coverage identifies the declared field without claiming complete coverage
    And those facets do not claim permission to execute a query
