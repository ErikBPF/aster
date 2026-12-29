@contract @native @flow-assistance @capability-skill-selection @module-skills.rs
Feature: Select authorized skill versions for assistance

  @test-skill_versions_remain_pinned_until_explicit_upgrade
  Scenario: Conversations keep the selected skill version
    Given Alice selected version "1" of skill "sql-review" for a conversation
    When version "2" of the skill is published
    Then the conversation still selects version "1"
    When Alice explicitly upgrades that selection to version "2"
    Then subsequent assistance selects version "2"

  @test-organization_sharing_requires_admin_and_revocation_hides_old_versions
  Scenario: Ordinary users cannot publish organization-wide skills
    Given Alice is not an administrator
    When Alice attempts to share a skill with the whole organization
    Then organization-wide publication is refused

  @test-admin_publishes_skill_with_visible_organization_scope
  Scenario: Administrators can publish organization-wide skills
    Given an administrator has registered a skill
    When the administrator shares it with the whole organization
    Then the skill is available to that organization's users
    And its sharing scope is shown in the AI tab

  @test-team_skill_rechecks_membership_and_fails_closed_on_authority_failure
  Scenario: Team sharing grants use but not editing
    Given Alice and Bob belong to team "analytics"
    And Eve does not belong to team "analytics"
    When Alice shares her skill "sql-review" with team "analytics"
    Then Bob can read and select the skill
    And Bob cannot modify Alice's skill
    And Eve cannot read the skill or its versions

  @test-personal_defaults_and_multiple_skills_are_explicit_and_isolated
  Scenario: Personal defaults initialize new conversations without upgrading pins
    Given Alice enabled two exact skill versions in her personal defaults
    When Alice starts a notebook or cell conversation
    Then both selected versions supply instructions to the model
    And Bob does not inherit Alice's defaults
    And changing defaults does not change existing conversation selections
    And explicitly switching all skills off stops new instruction injection

  @test-losing_skill_membership_blocks_old_conversation
  Scenario: Skill version pins do not preserve revoked access
    Given Bob selected version "1" of Alice's team skill in a conversation
    And the conversation already used the skill
    When Bob loses access to that skill
    Then his next conversation turn is refused before an upstream request
    And the response explains how to start a new session without that skill

  @test-deleting_skill_checks_owner_and_revisions_and_revokes_all_versions
  Scenario: Confirmed deletion revokes every skill version
    Given an owned skill with multiple versions
    When the owner confirms Delete with current content and sharing revisions
    Then all versions disappear from the library and cannot be resolved for future turns
    And existing conversation messages remain unchanged
    And conversations that used the skill require a new session before further turns
    And the deleted identifier cannot be reused
    But a non-owner, stale editor or cancelled confirmation cannot delete the skill
