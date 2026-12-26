# Native binding in team_git.rs validates the policy before connecting.
@contract @native @flow-notebooks
Feature: Team Git repositories have unambiguous ownership

  Scenario: Two teams cannot claim the same numeric repository target
    Given Alpha and Beta policy both name the same GitHub repository ID
    When Aster validates the team Git policy before startup
    Then it refuses the duplicate target before any workspace or Sync is active
