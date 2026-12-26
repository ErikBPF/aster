# Native bindings in gitstore.rs use hooks immediately before and after push.
@contract @native @flow-notebooks
Feature: Sync preserves commits across remote races and interrupted pushes

  Scenario: A remote branch change during Sync never rewrites history
    Given Alice has a local notebook commit on her authorized session branch
    When the remote ref is created, deleted, or advanced during Sync
    Then Aster refuses a stale ref update and retains the local commit
    And no non-fast-forward remote update occurs

  Scenario: A crash after push cannot conceal a deleted remote branch
    Given Aster durably recorded an intent for Alice's team repository, ref, and local commit
    When the push succeeds but Aster crashes before its success response
    And the remote branch is deleted before Alice retries
    Then Aster refuses to recreate the branch silently
    And the local commit remains available for explicit recovery
