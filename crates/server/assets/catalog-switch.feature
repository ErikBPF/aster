@contract @native @fixture @flow-compute @capability-catalog-switch @module-app.js
Feature: Require compatible compute after switching notebook catalogs

  @test-catalog_switch_invalidates_context
  Scenario: Changing catalog invalidates incompatible compute and data context
    Given the caller ran a query for orders with schema "sales" and engine "compute-a" in catalog "lake-a"
    When the caller changes to catalog "lake-b" with different connected engines
    Then the previous schema and engine are cleared and unavailable
    And Run requests an available compute target without submitting another query
    And the editor keeps the orders SQL for review
