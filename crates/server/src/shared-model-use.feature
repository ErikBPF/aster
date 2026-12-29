@contract @native @flow-assistance @capability-shared-model-use @module-shared_models.rs
Feature: Access to shared models in legacy deployments

  @test-grant_and_scoped_list_keep_shared_qwen_distinct_from_personal_qwen
  Scenario: Personal helpers remain private alongside shared models
    Given Alice and Bob each have a personal helper named "qwen"
    And an administrator registered a shared model named "qwen"
    And Alice is granted use of the shared model
    When Alice lists her available helpers
    Then her personal and the shared "qwen" are distinguishable
    And their selection references are "personal/qwen" and "shared/qwen"
    And Bob's personal registration is not returned

  @test-only_admin_can_register_a_shared_model
  Scenario: Only administrators manage shared registrations
    Given Alice is not an administrator
    When Alice attempts to create or change a shared model registration
    Then the shared registration is not changed

  @test-group_only_grant_requires_verified_membership
  Scenario: A group "analysts" grant independently authorizes shared model use
    Given an administrator grants a shared model only to group "analysts"
    And a signed-in caller has verified membership of "analysts" and permission to request assistance
    When that caller requests the shared model
    Then the registered model receives the request
    And request-supplied group membership cannot expand the caller's grants

  @test-editor_only_grant_requires_current_role
  Scenario: A role "editor" grant independently authorizes shared model use
    Given an administrator grants a shared model only to role "editor"
    And a signed-in caller has verified the role "editor" and permission to request assistance
    When that caller requests the shared model
    Then the registered model receives the request
    And request-supplied group membership cannot expand the caller's grants
    And after a downgrade to viewer the next request cannot list, select, generate or send with that model
    And the model receives no additional requests

  @test-registration_alone_does_not_enable_shared_use
  Scenario: A registration alone does not make a shared model usable
    Given an administrator registered a shared model during V8b1
    When an ordinary user lists helpers, selects one, or requests assistance
    Then that shared model is unavailable to that user
    And its endpoint receives no request

  @test-current_group_revocation_or_outage_overrides_saved_model
  Scenario: Removing group membership denies the first request with an old session
    Given Alice used a shared model granted only to group "analysts"
    And Alice saved that model as her notebook selection
    And the authoritative identity source removes Alice from group "analysts"
    And Alice's existing Aster session still contains the old group
    When Alice first lists, selects, or requests that shared model after the removal
    Then it is unavailable and the request is refused before calling the model
    And an unavailable authoritative membership check refuses access the same way

  @test-approved_https_routes_exact_scoped_credential_and_never_follows_redirect
  Scenario: Shared credentials stay server-side
    Given a caller is granted a shared model
    When the caller requests assistance using that shared model
    Then the server calls the registered endpoint and model
    And no shared token is returned to the caller

  @test-unapproved_and_credential_bearing_destinations_are_refused
  Scenario: Production shared models use administrator-approved HTTPS destinations
    Given an administrator has approved an HTTPS model endpoint
    When an administrator registers a shared model at that endpoint
    Then the registration is accepted
    And an unapproved endpoint or plain HTTP endpoint is refused

  @test-revoked_first_send_does_not_create_conversation_or_call_upstream
  Scenario: Revoked access cannot be bypassed using a saved selection
    Given Alice previously selected a shared model
    And her applicable shared-model grant has been removed
    When Alice requests assistance with the saved selection
    Then the request is refused before calling the model
