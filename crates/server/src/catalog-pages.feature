@contract @native @flow-catalogs @capability-catalog-pages @module-web.rs
Feature: Opening catalog pages

  Background:
    Given catalog "polaris-local" is registered

  @test-catalog_namespace_links_each_table
  Scenario: A namespace page lists its tables
    Given the caller is signed in as an editor
    And namespace "sales" holds tables "orders" and "customers"
    When the browser requests "/catalog/polaris-local/sales"
    Then the page links "/catalog/polaris-local/sales/orders"
    And the page links "/catalog/polaris-local/sales/customers"

  @test-catalog_table_renders_columns
  Scenario: A table page lists its columns
    Given the caller is signed in as an editor
    And table "sales.orders" has columns "id bigint" and "total decimal"
    When the browser requests "/catalog/polaris-local/sales/orders"
    Then the page lists column "id" and column "total"

  @test-catalog_page_requires_identity
  Scenario: Browsing requires a session
    Given no session cookie
    When the browser requests "/catalog"
    Then the response is a redirect to "/login"

  # web.rs catalog_namespace checks metadata visibility before catalog lookup.
  # Missing and restricted names must stay indistinguishable.
  @test-catalog_namespace_hides_registry_membership
  Scenario: An inaccessible namespace does not reveal whether a catalog exists
    Given the caller is signed in as an editor
    And catalog "restricted" is registered without a visible binding
    When the browser requests "/catalog/nope/sales" and "/catalog/restricted/sales"
    Then both responses are 403 with the same message
    And the server does not contact the restricted catalog
