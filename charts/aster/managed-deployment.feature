@contract @native @flow-service @capability-managed-deployment @component-Chart.yaml
Feature: Approved compute reaches a managed Aster deployment

  @test-managed_deployment
  Scenario: A managed release uses current identity and delegated compute
    Given a reviewed policy for sales on east and approved chat
    When the chart deploys with OIDC, current group lookup and protected Trino passthrough
    Then the server accepts the rendered inventory and rejects an unprotected binding
    And the deployment references existing credentials without enabling the legacy registry
