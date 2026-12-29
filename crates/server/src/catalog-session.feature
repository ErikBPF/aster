@contract @native @flow-catalogs @capability-catalog-session @module-lib.rs
Feature: Protected catalog session token forwarding

  A catalog marked protected browses with the signed-in user's provider token.
  The browse handlers that hold a session forward that token; an unauthenticated
  request carries none, and the protected catalog refuses rather than falling
  back to a server credential.

  @test-a_protected_catalog_uses_the_session_token
  Scenario: A protected catalog uses the session token
    Given a signed-in session holding a provider token
    When the caller browses a protected catalog
    Then the catalog receives that provider token

  @test-an_unauthenticated_request_to_a_protected_catalog_is_refused
  Scenario: An unauthenticated request to a protected catalog is refused
    Given no session holding a provider token
    When the caller browses a protected catalog
    Then the request is refused as forbidden
    And the catalog is never asked to browse

  @test-an_expired_session_token_is_not_forwarded_to_the_protected_catalog
  Scenario: An expired provider token cannot authorize catalog access
    Given the signed-in session holds an expired provider token
    When the caller browses a protected catalog
    Then the response is forbidden and the catalog receives no request
