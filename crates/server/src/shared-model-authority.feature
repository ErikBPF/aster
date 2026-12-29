@contract @native @flow-assistance @capability-shared-model-authority @module-current_identity.rs
Feature: Shared model grants use verified and current group evidence

  @test-callback_keeps_trusted_groups_and_ignores_forged_request_claims
  Scenario: Verified groups survive a session without accepting request claims
    Given Alice signs in through the provider with group "/org/analysts"
    When the browser submits forged admin roles and groups
    Then the session retains the verified group and editor role
    And the forged identity cannot access the admin audit

  @test-current_identity::tests::authentik_reads_direct_and_parent_groups_on_each_request
  Scenario: Current membership determines the role on each lookup
    Given an Authentik fixture with direct and parent role groups
    When the configured membership is removed
    Then the next lookup has no groups and only the viewer role

  @test-current_identity::tests::first_request_after_group_removal_refuses_group_and_derived_role_grants
  Scenario: Removing a role-grant group denies with the old derived role still in session
    Given the session still has its editor role and group
    When the current authority reports only viewer with no groups
    Then neither the editor nor the group grant permits shared model use
