@contract @native @fixture @flow-service @capability-replica-sessions @module-state.rs
Feature: Session and handshake state live in a shared store

  Background:
    Given the server is running with engine "trino-local" registered

  @test-state::tests::replica_accepts_session
  Scenario: A session created by one container is accepted by another
    Given a session for subject "alice" created through container "a"
    When the client sends that session cookie to container "b"
    Then the response is 200

  @test-state::tests::replica_revokes_session
  Scenario: A session revoked on one container is refused on another
    Given a session for subject "alice" created through container "a"
    When that session is revoked through container "b"
    And the client sends that session cookie to container "a"
    Then the response is 403

  @test-state::tests::sessions_are_shared_between_connections
  Scenario: Independent connections preserve verified identity
    Given Alice has signed in with a verified group
    When a second connection reads her session
    Then its verified subject, group, display name and UUID are preserved
