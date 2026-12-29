# Live binding: trino_policy_live.rs via just trino-data-policy-validation.
@contract @native @fixture @flow-compute @capability-trino-policy @module-trino_policy_live.rs
Feature: Delegated Trino enforces table permissions across catalogs

  @test-payroll_denial
  Scenario: Qualified SQL cannot bypass data policy
    Given Alice can query "sales" on "east" but cannot read "payroll"
    When Alice runs "SELECT * FROM payroll.hr.salaries" through "sales" on "east"
    Then the engine enforces Alice's restrictions and returns no payroll data

  @test-admitted_denial
  Scenario: Engine admission does not override catalog data denial
    Given the caller can use an engine connected to the selected catalog
    And the authoritative data policy denies the requested table
    When the caller queries that table through Aster
    Then no denied table data is returned

  @test-foreign_denial
  Scenario: Fully qualified SQL cannot bypass the selected catalog access boundary
    Given the caller successfully read an allowed fixture through a connected engine
    And the caller is denied data in catalog "foreign_catalog"
    When the caller submits fully qualified SQL for "foreign_catalog.private.orders" on that engine
    Then the authoritative backend denies the data access
    And no foreign table rows are returned

  @test-identity_denial
  Scenario: The backend applies different data permissions to two admitted users
    Given Alice and Bob are granted the same connected engine
    And catalog or engine policy permits Alice to read "sales.orders" but denies Bob
    When both users query "sales.orders" through Aster
    Then Alice receives the allowed fixture rows
    And the backend denies Bob's query under Bob's effective identity
    And no session or cached credential from Alice grants Bob access
