@contract @native @flow-catalogs @capability-openmetadata-browsing @module-lib.rs
# The server's catalog_browse tests use a local OpenMetadata HTTP fixture.
Feature: Browsing OpenMetadata schemas and tables

  Background:
    Given an openmetadata catalog named "om-local" pointed at an OpenMetadata deployment
    And "alice" is signed in as an editor

  @test-openmetadata_namespaces
  Scenario: Schemas are listed as namespaces
    When "alice" lists the namespaces of "om-local"
    Then the namespaces contain "trino.platform.sales"
    And the request went to "/api/v1/databaseSchemas"

  @test-openmetadata_schema_tables
  Scenario: Tables are listed for a schema
    When "alice" lists the tables of namespace "trino.platform.sales"
    Then the tables contain "orders"

  @test-openmetadata_required_columns
  Scenario: Columns carry their type and nullability
    When "alice" opens the schema of "orders"
    Then the columns contain "order_id" and "total"
    And the column "total" has type "DECIMAL(12,2)"
    And the column "order_id" is not nullable

  @test-openmetadata_unconstrained_column
  Scenario: An unconstrained column is nullable
    When "alice" opens the schema of "orders"
    Then the column "placed_at" is nullable

  @test-openmetadata_database_filter
  Scenario: Only the configured database is offered
    Given the catalog is configured with database "trino.platform"
    When "alice" lists the namespaces of "om-local"
    Then the request carries the database filter

  @test-unknown_openmetadata_table_is_not_found
  Scenario: An unknown table is a not-found error
    When "alice" opens the schema of "nope"
    Then the response is 404

  @test-openmetadata_anonymous_request
  Scenario: No token is sent when none is configured
    When "alice" lists the namespaces of "om-local"
    Then the request carries no Authorization header
