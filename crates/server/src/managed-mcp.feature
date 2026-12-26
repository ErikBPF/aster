@contract @flow-assistance @managed-access @managed-mcp
Feature: Managed access keeps the legacy MCP registry unavailable
  Scenario: Managed profiles cannot register a remote connection
    Given OIDC and current group lookup are configured with valid Terraform policy "r8"
    When an Admin and a User each try to register an MCP connection
    Then both requests are refused and neither profile sees connections or management rights
    And both AI settings pages signal managed access to the browser
