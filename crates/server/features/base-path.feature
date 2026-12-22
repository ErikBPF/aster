# Behavior contract: the server mounted under a configurable base path.
# Status: bound to `crates/server/tests/contracts.rs` (in-process router).
@contract @flow-service
Feature: Base-path mount
  A path-preserving gateway forwards a path prefix unchanged, so the server
  mounts its whole surface — routes and the Connect fallback — under the prefix
  and emits links under it. An empty prefix mounts at the root.

  Scenario: The health endpoint answers under the mount
    Given the server is mounted at "/aster"
    When the health endpoint is requested
    Then the response status is 200
    And the body is "ok"

  Scenario: An unauthenticated catalog page redirects inside the mount
    Given the server is mounted at "/aster"
    When the catalog page is requested under the mount
    Then the response status is 303
    And the response location is "/aster/login"

  Scenario: The Connect surface dispatches under the mount
    Given the server is mounted at "/aster"
    When the Connect endpoint is requested under the mount
    Then the response status is 200
    And the prefixed Connect call is dispatched

  Scenario: The default mount serves at the root
    Given the server is mounted at the root
    When the health endpoint is requested
    Then the response status is 200
    And the body is "ok"

  Scenario: The bare mount with a trailing slash is answered
    # What a browser asks for when the prefix is typed or linked with a trailing
    # slash. `nest` matches the prefix and the prefix with a path under it, but
    # not the bare prefix with a trailing slash, so a path-preserving gateway
    # cannot correct it and the server must.
    Given the server is mounted at "/aster"
    When the bare mount with a trailing slash is requested
    Then the response status is 303
    And the response location is "/aster"
