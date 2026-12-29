@contract @native @flow-notebooks @capability-pull-request-retry @module-github_app.rs
Feature: Open PR retries reuse a matching pull request

  @test-explicit_pull_request_retry_reuses_exact_repository_head_and_base
  Scenario: Retrying Open PR returns the existing matching request
    Given Alice has an open pull request for her repository, branch and approved base
    When Alice repeats Open PR for that same repository, branch and base
    Then Aster returns the existing pull request
    And it does not create a duplicate pull request
