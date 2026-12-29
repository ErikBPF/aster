@contract @native @flow-assistance @capability-mcp-access @module-mcp.rs
Feature: Control registration and use of MCP connections

  @test-mcp_registry_is_admin_managed_encrypted_and_freshly_scoped
  Scenario: Only administrators register MCP servers
    Given Alice is an ordinary signed-in user
    When Alice registers a remote MCP connection
    Then registration is refused
    And no connection is persisted

  @test-mcp_team_discovery_uses_current_membership
  Scenario: A team grant controls tool discovery
    Given an administrator registered a remote MCP server
    And granted its use to team "analytics"
    When a current member of team "analytics" opens available tools
    Then the connection is available
    And users without a grant cannot discover its tools

  @test-mcp_revocation_stops_discovery_and_dispatch
  Scenario: Revocation prevents the next external tool call
    Given Alice selected an authorized MCP connection
    When an administrator revokes Alice's access
    Then Alice's next tool call is refused before contacting the server

  @test-mcp_direct_discovery_is_subject_specific
  Scenario: A direct user grant controls tool discovery
    Given an administrator registered a remote MCP server
    And granted its use directly to Alice
    When Alice opens available tools
    Then the connection is available
    And Bob without a grant cannot discover its tools

  @test-mcp_calls_require_exact_single_use_confirmation_unless_admin_approved_read
  Scenario: Admin-approved read tools run without another confirmation
    Given an administrator approved the current definition of a tool as read-only
    And Alice has access to its enabled connection
    When Alice runs the tool with valid arguments
    Then the server executes the read without requesting confirmation

  @test-mcp_changing_confirmation_binds_request_and_revision
  Scenario: Changing actions require an exact single-use confirmation
    Given Alice has access to a tool not approved as read-only
    When Alice requests the tool with arguments
    Then no tool call is sent before she confirms
    And the confirmation identifies the connection, tool and exact arguments
    And changing the arguments, user or connection revision invalidates confirmation
    And a consumed or expired confirmation cannot execute again

  @test-notebook_browser::notebook_tool_confirmation
  Scenario: Enabled notebook MCP tools respect confirmation and conversation boundaries
    Given no MCP connection is enabled in a new conversation
    When Alice enables an authorized connection
    Then only that connection's tools are offered to the model
    And admin-approved reads can execute without another confirmation
    But a changing action waits for confirmation showing its exact arguments
    And concurrent or repeated confirmations dispatch the action at most once
    And confirmation cannot move to another user, notebook, cell or session
    And interrupted actions are never automatically retried
    And revoked historical MCP access blocks later model requests

  @test-skill_text_cannot_offer_or_invoke_restricted_tools
  Scenario: Skill text cannot grant MCP access
    Given Alice can read a skill that instructs her model to use a restricted tool
    And Alice has no grant for that tool's MCP connection
    When the model requests the restricted tool
    Then the call is refused before contacting the server
    And no bundled skill code is executed
