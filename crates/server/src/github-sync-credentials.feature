@contract @native @flow-notebooks @capability-github-sync-credentials @module-github_app.rs
Feature: GitHub Sync uses repository-scoped credentials

  @test-repository_identity_requires_exact_installation_and_numeric_id
  Scenario: The installation token is limited to one verified team repository
    Given team Alpha's target records a verified installation and numeric repository ID
    When Aster requests an installation token for Alice's authorized branch
    Then the request names only that repository ID and contents write permission
    And a token for another installation or repository is never used for Sync

  @test-sync_excludes_credentials_and_refuses_redirects
  Scenario: GitHub credentials stay out of notebook and process artifacts
    Given Aster receives a short-lived installation token for a verified team target
    When Aster fetches and pushes the authorized branch over HTTPS
    Then no token appears in process arguments, local Git config, notebook files, or logs
    And an authentication redirect to another host is refused
