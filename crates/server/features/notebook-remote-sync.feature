@contract @unautomated
Feature: GitHub-backed notebook synchronization
  Each team configures its GitHub repository and default branch; that team's
  repository holds its members' personal/session branches.
  Remote synchronization is distinct from a local commit.

  Scenario: A clean remote advance refreshes local content before editing
    Given the intended remote branch contains every local commit
    And the editor and checkout have no unsaved changes or unresolved Sync intent
    When Alice synchronizes after another authorized remote commit
    Then Aster fast-forwards the local branch and refreshes notebook revisions
    And a dirty editor instead receives a conflict without replacement
