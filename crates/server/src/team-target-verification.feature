@contract @native @fixture @flow-notebooks @capability-team-repositories @module-team_git.rs
Feature: A team Git target requires current identity and version checks

  @test-team_target_verification
  Scenario: A stale or unverified team target cannot be activated
    Given a designated maintainer has a verified team group UUID
    And the team's current target has a recorded version and repository ID
    When a caller with only a matching group path or stale target version changes it
    Then Aster refuses without changing the target or audit trail
    And a repository transfer or installation change requires fresh verification
