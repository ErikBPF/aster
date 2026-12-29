@contract @flow-service @oidc-startup @capability-provider-sign-in @module-lib.rs
Feature: Configuring OIDC disables development identity by default

  Scenario: The dev identity seam is refused once a provider is configured
    Given a local server without an issuer accepts the development header for Alice
    When the same request to "/api/notebooks" sends "x-aster-subject: alice" with ASTER_OIDC_ISSUER set
    Then the response is 403
    And the server requires sign-in
