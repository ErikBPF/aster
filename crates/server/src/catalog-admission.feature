@contract @native @flow-catalogs @capability-catalog-admission @module-catalog_analysis.rs
Feature: Admit exact table bindings for inspection
  @test-catalog_detail_uses_exact_contract_binding
  Scenario: Only the admitted physical binding supplies comparison evidence
    Given two catalogs have tables named orders
    When I open the table in the warehouse catalog
    Then the contract comparison comes from the exact binding
    And permissions identify the contract for the selected catalog and namespace
    And preview without authorized compute is unavailable

  @test-preview_requires_current_contract_and_grants
  Scenario: A preview is bound to the still-admitted document
    Given a mock orders table and an authorized editor
    When the supplied digest matches the current contract
    Then the sample includes a mock order
    And stale digests and revoked grants both return forbidden without sample rows

  @test-catalog_analysis::tests::preview_binding_is_unambiguous
  Scenario: Do not guess a preview binding
    Given a catalog with one protected engine binding
    Then a second engine or a second catalog for the same native target disables preview
