@contract @flow-service @capability-session-refusal @module-lib.rs
Feature: A supplied session takes precedence over development identity
  Background:
    Given the server is running with engine "trino-local" registered

  Scenario: An idle session expires even if its cookie is still presented
    Given a session last used more than ASTER_SESSION_TTL_SECONDS ago
    When the client requests "/api/notebooks" with its cookie
    Then the response is 403
    And the error identifies an expired session

  Scenario: An unreadable session store fails closed
    Given the session store is unreachable
    When the client requests "/api/notebooks" with a session cookie
    Then the response is 403
    And the dev identity seam is not used as a fallback
