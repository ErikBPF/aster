@contract @journey @flow-compute
Feature: Run a query only on permitted compute
  An editor's engine grant controls execution across both client protocols.

  Background:
    Given the server runs with engine "trino-local" and catalog "polaris-local"

  Scenario: Alice discovers authorized compute and runs a query
    Given subject "alice" is granted engine "trino-local"
    When subject "alice" lists engines for browse catalog "polaris-local"
    Then only engine "trino-local" is offered
    When "alice" calls RunQuery on "trino-local" with "SELECT 1"
    Then the call reaches the engine
    And the audit trail records the query for "alice"

  Scenario: Knowing an engine name does not let Bob bypass his grants
    Given subject "bob" has no grant for engine "trino-local"
    When subject "bob" sends a query to "trino-local"
    Then the response status is 403
    And the engine was not called
    And a refused audit event is recorded for subject "bob"
