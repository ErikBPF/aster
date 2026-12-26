# github_app.rs and notebook_git_https.rs via just github-app-adapter-validation.
@contract @native @flow-notebooks
Feature: GitHub Sync uses repository-scoped credentials

  Scenario: The installation token is limited to one verified team repository
    Given team Alpha's target records a verified installation and numeric repository ID
    When Aster requests an installation token for Alice's authorized branch
    Then the request names only that repository ID and contents write permission
    And a token for another installation or repository is never used for Sync

  Scenario: GitHub credentials stay out of notebook and process artifacts
    Given Aster receives a short-lived installation token for a verified team target
    When Aster fetches and pushes the authorized branch over HTTPS
    Then no token appears in process arguments, local Git config, notebook files, or logs
    And an authentication redirect to another host is refused
