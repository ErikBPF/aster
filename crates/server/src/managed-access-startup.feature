@contract @flow-service @managed-access
Feature: Managed access validates its startup dependencies

  Scenario: A missing policy cannot revive prior grants
    Given legacy grants exist and the required policy file is missing
    When Aster starts
    Then it does not become ready to serve protected requests

  Scenario: Access policy works independently of optional registries
    Given OIDC and current group lookup are configured with valid Terraform policy "r8"
    And the legacy shared model registry and team Git are disabled
    When Aster starts with healthy runtime stores
    Then an Admin can inspect "r8"
    And a User with an approved shared chat grant can chat without a database registration
