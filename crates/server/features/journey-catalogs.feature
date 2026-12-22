@contract @journey @flow-catalogs
Feature: Discover a table and share its meaning
  Scenario: An editor turns a visible table into a data contract
    Given the server runs with engine "trino-local" and catalog "polaris-local"
    And subject "alice" has a visible catalog "polaris-local" with schema "default" and table "orders"
    When Alice selects catalog "polaris-local" schema "default" table "orders"
    Then the detail lists the observed columns
    And the permissions do not expose a raw binding secret
    When "alice" renders the "default" table "orders" as "odcs"
    Then the response carries an odcs contract with fields
