@contract @native @flow-notebooks @capability-workspace-checkout @implementation-gitstore.rs
Feature: A shallow checkout starts at the exact approved base

  @test-shallow_clone_starts_at_verified_base
  Scenario: Initial checkout uses shallow history
    Given Alice may clone a team-approved repository whose history exceeds the initial clone depth
    And the configured base is available within that initial depth
    When Aster creates her initial checkout
    Then her checkout has shallow Git history
    And its active branch starts at the verified configured base commit

  @test-moved_default_never_replaces_pinned_base
  Scenario: A base outside initial shallow history is not silently replaced
    Given the configured base commit is older than the initial clone depth
    When Alice creates a checkout
    Then Aster either obtains and verifies that exact base within its limits or reports failure
    And it never substitutes the latest default-branch commit as the requested base
