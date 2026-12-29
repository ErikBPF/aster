@contract @native @flow-catalogs @capability-generic-table-metadata @module-lib.rs
# The polaris_generic tests use fixture metadata and do not read Delta data.
Feature: Polaris generic metadata stays separate from Iceberg schema reads
  Generic table registration is distinct from Iceberg table metadata and from
  actual Delta data access. The evaluation reports each capability separately.

  @test-polaris_generic_paginates_loads_and_marks_schema_unavailable
  Scenario: Page generic identifiers and load metadata through the distinct API
    Given an Iceberg table and two generic tables share one namespace
    And a fake Generic Table list returns a page token for its second page
    When Aster browses the namespace with generic metadata enabled
    Then it lists each table once with its format
    And it loads generic metadata from the Generic Table endpoint
    And no generic table is loaded as an Iceberg schema

  @test-delta_without_location_has_no_schema
  Scenario: Optional location and unavailable schema are explicit
    Given a generic Delta table has no base location
    When Aster loads the generic entry
    Then its base location is unavailable
    And its schema is unavailable rather than empty

  @test-polaris_generic_denied_list_and_load_are_errors
  Scenario: Denied generic metadata is not an empty browse
    Given Polaris denies a Generic Table list or load request
    When Aster browses the namespace
    Then the browse fails with an upstream error

  @test-polaris_generic_rejects_credential_bearing_location
  Scenario: Invalid generic location is not returned to callers
    Given Polaris returns a malformed or credential-bearing base location
    When Aster loads the generic entry
    Then the load fails with an upstream error
    And no credential-bearing location is returned to callers

  @test-registered_orders_delta_keeps_its_location
  Scenario: Discover a registered Delta table through the generic-table API
    Given a Polaris namespace contains a generic table named "orders_delta"
    And its registered format is "delta" and its location contains a Delta fixture
    When Aster lists and loads that table
    Then the table is identified as Delta
    And its registered location is retained without being treated as Iceberg metadata
