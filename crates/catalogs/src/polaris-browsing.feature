@contract @native @flow-catalogs @capability-polaris-browsing @module-lib.rs
# Local Iceberg REST fixtures drive catalog_quality and the server catalog_browse tests.
Feature: Polaris catalog navigation

  aster reads namespaces, tables and columns through the Iceberg REST catalog
  API, so the catalog tab works against Polaris today and any other
  Iceberg-compatible catalog behind the same trait.

  @test-polaris_namespace_labels_keep_levels
  Scenario: Namespaces are listed for a catalog
    Given a catalog endpoint that answers the namespace listing
    When the catalog lists namespaces
    Then the multi-level names are presented with their levels joined

  @test-polaris_tables_keep_namespace
  Scenario: Tables are listed for a namespace
    Given a namespace holding several tables
    When the catalog lists tables for that namespace
    Then each table is returned with its namespace

  @test-polaris_columns_keep_schema_order_and_types
  Scenario: A table schema is read for the catalog tab
    Given a table registered with typed columns
    When the catalog reads that table's schema
    Then the columns are returned in order with their types

  @test-unknown_polaris_table_is_not_found
  Scenario: An unknown table is a not-found error
    Given a table that is not registered
    When the catalog reads that table's schema
    Then the caller sees a not-found error and the process stays up

  @test-polaris_outage_is_visible
  Scenario: An unreachable catalog degrades instead of failing
    Given a catalog endpoint that does not answer
    When the catalog health is checked
    Then the health is unavailable
    And a page rendered from it shows the error without a stack trace

  @test-polaris_sends_configured_bearer
  Scenario: A configured bearer token is attached to requests
    Given a catalog configured with an access token
    When the catalog calls the Iceberg REST API
    Then the request carries that token as a bearer credential

  @test-polaris_exchanges_credentials_before_browsing
  Scenario: OAuth2 client credentials are exchanged for a token
    Given a catalog configured with a client id and secret but no token
    When the catalog calls the Iceberg REST API
    Then the credentials are exchanged for an access token
    And the request carries that token as a bearer credential
