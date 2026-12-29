@contract @native @fixture @flow-notebooks @capability-team-repositories @module-team_git.rs
Feature: Workspace access follows current team membership

  @test-team_membership_revocation
  Scenario: Removing current UUID membership revokes an active workspace session
    Given Alice has an active verified session with a cached Alpha group path
    And the current identity provider confirms Alice's Alpha member UUID
    When Alice is removed from that current group while her session remains active
    Then Alpha notebook read, save, recovery, Sync, conversation and helper requests are refused
    And a team-qualified Connect conversation request is refused before a helper call
