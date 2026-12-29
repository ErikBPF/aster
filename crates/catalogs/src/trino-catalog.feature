@contract @native @flow-catalogs @capability-trino-catalog @module-trino.rs
# The trino_catalog tests use local HTTP fixtures.
Feature: Native Trino catalog metadata
  @test-paginated_native_metadata_uses_exact_alias_and_identity
  Scenario: Browse native aliases through complete paginated metadata
    Given separate catalog registrations select native tpch and tpcds aliases
    When namespaces, table descriptors and column schemas are requested
    Then exact aliases and structured namespace identities are retained
    And columns retain their native types and nullability

  @test-quotes_hostile_identifiers_and_literals_without_splitting_namespaces
  Scenario: Treat hostile identifiers as data
    When catalog, namespace or table names contain SQL punctuation
    Then catalog identifiers and metadata filter literals are quoted independently

  @test-refuses_malformed_errors_incomplete_and_duplicate_metadata
  Scenario: Refuse untrusted or incomplete observations
    When metadata is malformed, duplicated, incomplete or reports a query error
    Then the complete observation fails without exposing upstream error text

  @test-refuses_off_origin_userinfo_fragment_and_repeated_continuations
  Scenario: Refuse unsafe metadata continuations
    When the catalog receives an off-origin, userinfo, fragment or repeated continuation
    Then the catalog refuses to follow it

  @test-bounds_pages_rows_and_total_bytes
  Scenario: Bound complete metadata operations
    When pagination exceeds 64 requests, 4 MiB or 10000 rows
    Then the complete observation fails instead of returning partial metadata

  @test-pages_share_one_deadline
  Scenario: Bound the entire metadata operation in time
    When each of two pages takes six seconds to arrive
    Then the catalog refuses the incomplete observation
    And all pages share one 10-second deadline
