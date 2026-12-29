@contract @native @flow-catalogs @capability-file-contracts @module-web.rs
Feature: Editors can inspect contract fields and semantic types

  Background:
    Given the server loads ASTER_CONTRACTS_DIR with an explicit unprotected catalog binding

  @test-contract_page_lists_required_field
  Scenario: A contract file is listed
    Given a contract file "orders.json" with name "orders" and a required "id" field
    When "alice" opens /contracts
    Then the page names the contract "orders"
    And the page lists the field "id"

  @test-contract_page_marks_odcs_measure
  Scenario: A real ODCS v3.2 yaml contract is listed
    Given a contract file "orders.odcs.yaml" written in ODCS v3.2 with an "orders" schema of three properties
    When "alice" opens /contracts
    Then the page names the contract "orders"
    And the page lists the field "total" marked as a "measure"
