@contract @flow-compute @managed-access
Feature: Compute access follows current grants

  Scenario: Restricted access requires an enforcing backend
    Given the only binding for restricted catalog "payroll" uses an unrestricted service identity
    When a caller requests a payroll query
    Then Aster refuses execution before submitting SQL

  Scenario: An identity outage cannot authorize cached access
    Given Alice has a saved selection for "east" and a session with old group claims
    When current membership cannot be verified
    Then a new request to run on "east" is refused before execution

  Scenario: Group membership preserves complete catalog and target pairs
    Given Alice belongs to "sales-east" and "research-west"
    And both "east" and "west" are connected to both catalogs
    When Alice selects "sales"
    Then only "east" is offered and a direct request for "sales" on "west" is refused
    And Alice can still use "west" for "research"

  Scenario: Policy replacement keeps personal state separate
    Given Alice has a private preference and a recorded query under "r7"
    When Aster loads "r8" without Alice's former resource grants
    Then the preference and audit record remain stored
    And the preference cannot restore access
