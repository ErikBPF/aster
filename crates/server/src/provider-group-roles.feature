@contract @native @flow-service @capability-provider-sign-in @implementation-identity.rs
Feature: Provider groups decide the aster role
  After token verification the highest matching group wins.

  @test-identity::tests::empty_groups_grant_viewer
  Scenario: An empty group list grants viewer access
    Given the verified ID token has no groups in its groups array
    Then the caller is granted only the viewer role

  @test-identity::tests::editor_group_grants_editor
  Scenario: The editor group grants editor access
    Given the verified ID token groups are "aster-editors"
    Then the caller is granted only the editor role

  @test-identity::tests::admin_group_takes_precedence
  Scenario: Admin takes precedence over editor
    Given the verified ID token groups are "aster-editors" and "aster-admins"
    Then the caller is granted only the admin role

  @test-identity::tests::unrelated_group_grants_viewer
  Scenario: An unrelated group grants viewer access
    Given the verified ID token groups are "some-other-group"
    Then the caller is granted only the viewer role
