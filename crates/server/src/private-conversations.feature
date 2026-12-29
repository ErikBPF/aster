@contract @native @flow-assistance @capability-private-conversations @module-conversations.rs
Feature: Replay private notebook helper conversations

  @test-conversations_replay_private_history_and_reject_failed_or_stale_turns
  Scenario: Follow-up questions survive reload
    Given Alice has exchanged a question and answer in notebook sales
    When Alice sends a follow-up question
    Then the helper receives the saved user and assistant messages
    And reloading sales shows both completed exchanges

  @test-conversations_isolate_owner_and_notebook
  Scenario: Conversations are isolated
    Given Alice has a conversation in sales
    When Bob opens sales or Alice opens another notebook
    Then that conversation's messages are not returned

  @test-conversation_limits_preserve_history
  Scenario: History has explicit limits
    When a prompt exceeds 8 KiB or a reply exceeds 32 KiB
    Then the turn is refused without changing saved history
    And a transcript exceeding 200 messages or 256 KiB is refused without truncation

  @test-notebook_history_is_local_and_upstream_attempts_are_isolated
  Scenario: Persisted conversations do not select provider sessions
    Given Alice has a completed exchange in a notebook conversation
    When her follow-up includes a forged upstream session header
    Then the conversation keeps its local identifier and replays the saved exchange
    And the helper receives a fresh identifier distinct from the forged and local values

  @test-chat_grounding_carries_admitted_schema_without_unadmitted_contracts
  Scenario: A table name retrieves its admitted schema without selecting a contract
    Given a loaded data contract and an admitted catalog table named "orders"
    When Alice asks a question naming orders without an explicit contract selection
    Then the helper receives the table schema without the contract description or semantic model
    And an unrelated follow-up carries no new catalog reference material

  @test-session_deletion_is_owned_revision_checked_and_does_not_resurrect
  Scenario: Delete only a settled conversation at the revision its owner reviewed
    Given Alice has a private session with saved messages
    When a different subject, a stale client or a client with an unresolved tool turn requests deletion
    Then deletion is refused
    And a successful owner deletion keeps other sessions intact

  @test-session_deletion_is_bound_to_team_workspace_and_login_session
  Scenario: Deletion is scoped to the original team, workspace and login session
    Given Alice uses the same notebook name in multiple workspaces
    When Alice requests deletion from a different team, workspace or login session
    Then the conversation is not found
    And Alice can still delete it from the original workspace
