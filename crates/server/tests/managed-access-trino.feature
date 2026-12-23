# Live binding: trino_policy_live.rs via just trino-data-policy-validation.
@contract @native @flow-compute
Feature: Delegated Trino enforces table permissions across catalogs

  Scenario: Qualified SQL cannot bypass data policy
    Given Alice can query "sales" on "east" but cannot read "payroll"
    When Alice runs "SELECT * FROM payroll.hr.salaries" through "sales" on "east"
    Then the engine enforces Alice's restrictions and returns no payroll data
