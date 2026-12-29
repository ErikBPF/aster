@contract @native @fixture @flow-assistance @capability-shared-model-storage @module-shared_models_pg.rs
Feature: Shared model access and encryption survive storage reopen

  @test-shared_models_pg::tests::grant_revision_and_audit_survive_reopen
  Scenario: Replacing grants has a revision and an audit trail
    Given an administrator granted group access to a shared model at revision one
    When another administrator replaces its grants using revision one
    Then the replacement has revision two and a durable actor/time record
    And a concurrent replacement using revision one conflicts without changing access

  @test-shared_models_pg::tests::postgres_tokens_are_encrypted_restart_safe_and_rotation_is_atomic
  Scenario: Shared tokens are encrypted in PostgreSQL
    Given an administrator registered a shared model with a token
    When the registration is persisted and the service reopens storage with its application key
    Then the database contains ciphertext instead of the token
    And the granted caller can still resolve the shared model credential
    And a missing or wrong application key refuses use
