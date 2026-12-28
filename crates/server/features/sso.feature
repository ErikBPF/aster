@contract @unautomated
Feature: Sign in through the identity provider

  The server authenticates callers with OpenID Connect, or with the dev
  identity seam while no provider is configured.

  Background:
    Given the server is running with engine "trino-local" registered

  Scenario: The dev identity seam is refused once a provider is configured
    Given the server runs with ASTER_OIDC_ISSUER set
    When the client sends header "x-aster-subject: alice"
    And the client requests "/api/notebooks"
    Then the response is 403

  Scenario Outline: Provider groups decide the aster role
    Given an ID token whose groups claim is "<groups>"
    Then the caller is granted role "<role>"

    Examples:
      | groups                          | role   |
      |                                 | viewer |
      | aster-editors                   | editor |
      | aster-editors,aster-admins      | admin  |
      | some-other-group                | viewer |
