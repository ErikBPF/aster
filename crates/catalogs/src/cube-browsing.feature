@contract @native @flow-catalogs @capability-cube-browsing @module-lib.rs
# The server's catalog_browse tests use a local Cube HTTP fixture.
Feature: Browsing Cube models and views

  Background:
    Given a cube catalog named "cube-local" pointed at a Cube deployment
    And "alice" is signed in as an editor

  @test-cube_meta_namespaces
  Scenario: The compiled model is read from the meta endpoint
    When "alice" lists the namespaces of "cube-local"
    Then the namespaces are "cubes" and "views"
    And the request went to "/cubejs-api/v1/meta"

  @test-cube_tables
  Scenario: A cube is listed as a table
    When "alice" lists the tables of namespace "cubes"
    Then the tables contain "Orders"

  @test-cube_measures_and_dimensions
  Scenario: Measures and dimensions become columns
    When "alice" opens the schema of "Orders"
    Then the columns are "Orders.count", "Orders.total", "Orders.status" and "Orders.placed_at"
    And the column "Orders.status" has type "string"

  @test-cube_view_tables
  Scenario: A view is browsable too
    When "alice" lists the tables of namespace "views"
    Then the tables contain "Sales"

  @test-unknown_cube_is_not_found
  Scenario: An unknown cube is a not-found error
    When "alice" opens the schema of "NotACube"
    Then the response is 404

  @test-cube_custom_base_path
  Scenario: A custom base path is honoured
    Given the catalog is configured with base path "analytics"
    When "alice" lists the namespaces of "cube-local"
    Then the request went to "/analytics/v1/meta"
