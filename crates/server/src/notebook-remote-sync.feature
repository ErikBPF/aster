@contract @native @flow-notebooks @capability-team-sync @module-notebook_workspaces.rs
Feature: Team Sync only publishes local commits

  @test-sync_never_pulls_a_clean_remote_advance
  Scenario: Sync refuses a clean remote advance without replacing the notebook
    Given Alice has synchronized a local notebook and has no unsaved changes
    And another editor pushes a new commit on the same remote branch
    When Alice requests Sync
    Then Aster reports a conflict
    And both branch heads and the local notebook remain unchanged
