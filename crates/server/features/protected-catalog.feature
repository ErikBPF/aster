# Behavior contract: the server forwards a session token to a protected catalog.
# Status: bound to crates/server/tests/protected_catalog.rs
# (`cargo test -p aster-server --test protected_catalog`).
@contract @native
Feature: Protected catalog session token forwarding

  A catalog marked protected browses with the signed-in user's provider token.
  The browse handlers that hold a session forward that token; an unauthenticated
  request carries none, and the protected catalog refuses rather than falling
  back to a server credential.

  Scenario: A protected catalog uses the session token
    Given a signed-in session holding a provider token
    When the caller browses a protected catalog
    Then the catalog receives that provider token

  Scenario: An unauthenticated request to a protected catalog is refused
    Given no session holding a provider token
    When the caller browses a protected catalog
    Then the request is refused as forbidden
    And the catalog is never asked to browse
