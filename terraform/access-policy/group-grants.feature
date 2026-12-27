@contract @native @flow-service @capability-managed-deployment @module-main.tf
Feature: A Terraform module publishes Aster access grants

  @test-group_grants
  Scenario: A release preserves exact grants and secret references
    Given separate Admin and User groups with explicit sales, east and summary chat grants for User
    When Terraform prepares the chart values twice
    Then Aster accepts the same policy bytes with only token environment names
    And revoking a grant changes the digest without granting Admin resource access
