@contract @native @fixture @flow-notebooks @capability-workspace-checkpoints @module-workspace.rs
Feature: Recoverable multi-repository notebook workspaces
  A user works on one active branch per repository checkout.
  Draft persistence, Git commits and remote publication are separate actions.

  @test-workspace_two_repositories
  Scenario: Two authorized repositories retain their own notebook branches
    Given Alice may use team Alpha repositories "analytics" and "reports"
    When Alice clones both into her workspace
    And creates notebook "workspace-sales" on her "analysis" branch in "analytics"
    And creates notebook "workspace-sales" on her "reports" branch in "reports"
    Then each notebook shows its own repository and active branch
    And editing one notebook does not change the other repository

  @test-workspace_unpublished_recovery
  Scenario: A recovered checkout includes unpublished work
    Given Alice has an object-storage checkpoint of her workspace
    And it contains a local commit, an uncommitted notebook edit and an untracked file
    When the local checkout is lost and Alice restores the workspace
    Then the same active branch and local commit are available
    And the uncommitted edit and untracked file retain their content
    And the unpublished work is not reported as pushed

  @test-workspace_explicit_pr
  Scenario: The user opens a pull request explicitly
    Given Alice has pushed her authorized branch to its team-approved repository
    When Alice requests Open PR against its approved base branch
    Then Aster displays a pull request for that repository, head and base
    And the base branch is not changed by creating the pull request

  @test-workspace_owner_boundary
  Scenario: App access does not grant cross-user checkout access
    Given Alice and Bob have separate workspaces in the same team repository
    When Bob attempts to open, restore or push Alice's checkout through Aster
    Then Aster refuses each operation
    And Alice's files, Git refs and recovery checkpoints are unchanged

  @test-workspace_failed_checkpoint
  Scenario: A failed checkpoint preserves the previous recoverable workspace
    Given Alice has a successful checkpoint containing notebook SQL "SELECT 1"
    And a new checkpoint containing "SELECT 2" fails to become durable
    When Alice restores the last successful checkpoint
    Then notebook SQL is "SELECT 1"
    And Aster does not report the failed checkpoint as recoverable
