@contract @native @flow-assistance @capability-personal-model-permissions @module-personal_models.rs
Feature: Manage personal registrations with explicit permission

  @test-admin_grant_unlocks_private_registration
  Scenario: Personal registration requires an administrator grant
    Given Alice has no personal-model registration permission
    When Alice attempts to register a model with a name, URL and token
    Then registration is refused
    When an administrator grants Alice personal-model registration permission
    And Alice registers a model with a name, valid URL and token
    Then Alice sees her registration in the AI tab
    And the token is not returned in the registration response

  @test-personal_revocation_blocks_saved_turn_but_preserves_owner_cleanup
  Scenario: Revoked personal-model permission blocks saved use
    Given Alice registered a personal model while permitted
    And Alice selected it in a conversation
    When an administrator revokes her personal-model permission
    Then subsequent registration and updates are refused
    And subsequent assistance with that saved model makes no upstream request
    And the existing registration is retained for recovery
    And Alice can delete her own registration
