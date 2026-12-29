@contract @native @flow-catalogs @capability-protected-catalog @module-lib.rs
Feature: Protected catalog token passthrough

  A catalog marked protected holds no server credential. Its browse calls carry
  the signed-in user's provider token instead, so the catalog enforces per-user
  authorization. Without an unexpired session token the browse is refused; it
  never falls back to a server credential.

  @test-a_protected_catalog_browses_with_the_callers_token
  Scenario: A protected catalog browses with the caller's token
    Given a protected catalog registered without a server credential
    When the caller browses with its own provider token
    Then the backend request carries that caller token

  @test-the_registered_protected_instance_refuses_without_a_session
  Scenario: A registered protected catalog refuses without a session
    Given a protected catalog registered without a server credential
    When the caller browses with no provider token
    Then the browse is refused as unauthorized
    And no backend request is made

  @test-an_unprotected_catalog_keeps_its_configured_credential
  Scenario: An unprotected catalog keeps its configured credential
    Given an unprotected catalog registered with a configured token
    When the caller browses with a different provider token
    Then the backend request carries the configured token

  @test-a_protected_catalog_rejects_a_server_credential
  Scenario: A protected catalog rejects a server credential
    Given a catalog marked protected that also carries a token or credential
    When the catalog is registered
    Then registration is refused as invalid
