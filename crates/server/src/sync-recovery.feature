@contract @native @flow-notebooks @capability-team-sync @implementation-gitstore.rs
Feature: Sync preserves commits across remote races and interrupted pushes

  @test-gitstore::tests::remote_ref_created_during_sync_requires_a_new_observation
  Scenario: A remote branch created during Sync is never overwritten
    Given Alice has a local notebook commit on her authorized session branch
    When the remote ref is created during Sync
    Then Aster refuses the stale update and retains the local commit
    And the remote ref remains as the other writer left it

  @test-gitstore::tests::remote_ref_deleted_during_sync_is_not_recreated
  Scenario: A remote branch deleted during Sync is never overwritten
    Given Alice has a local notebook commit on her authorized session branch
    When the remote ref is deleted during Sync
    Then Aster refuses the stale update and retains the local commit
    And the remote ref remains as the other writer left it

  @test-gitstore::tests::remote_ref_advanced_during_sync_preserves_both_commits
  Scenario: A remote branch advanced during Sync is never overwritten
    Given Alice has a local notebook commit on her authorized session branch
    When the remote ref is advanced during Sync
    Then Aster refuses the stale update and retains the local commit
    And the remote ref remains as the other writer left it

  @test-gitstore::tests::pending_push_survives_lost_ack_and_ref_deletion
  Scenario: A crash after push cannot conceal a deleted remote branch
    Given Aster durably recorded an intent for Alice's team repository, ref, and local commit
    When the push succeeds but Aster crashes before its success response
    And the remote branch is deleted before Alice retries
    Then Aster refuses to recreate the branch silently
    And the local commit remains available for explicit recovery
