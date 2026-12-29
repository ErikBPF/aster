@contract @native @fixture @flow-compute @capability-audit-persistence @module-store.rs
Feature: Audit trail durability

  Background:
    Given the server is running with engine "trino-local" registered

  @test-restart_audit
  Scenario: Audit trail survives a server restart
    Given the metadata store is Postgres
    And subject "alice" has run a query
    When the server restarts
    Then the audit event for subject "alice" is still listed
