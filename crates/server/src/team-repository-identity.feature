# Native binding in team_git.rs validates the policy before connecting.
@contract @native @flow-notebooks @capability-team-repositories @module-team_git.rs
Feature: Team Git repositories have unambiguous ownership

  @test-team_git::tests::one_repository_id_cannot_be_assigned_to_two_team_policies
  Scenario: Two teams cannot claim the same numeric repository target
    Given Alpha and Beta policy both name the same GitHub repository ID
    When Aster validates the team Git policy before startup
    Then it refuses the duplicate target before any workspace or Sync is active
