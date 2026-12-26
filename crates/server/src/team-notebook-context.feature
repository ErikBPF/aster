@contract @flow-notebooks @team-context
Feature: Team notebook context across REST, Connect and browser actions

  Scenario: Conversation memory follows the server-derived workspace
    Given Alice has the same notebook ID in Alpha, Beta and two Alpha sessions
    When Alice opens each notebook's conversation
    Then each team and session has a distinct private transcript
    And no request-supplied branch or workspace key can select another transcript

  Scenario: Helper choice follows the server-derived workspace
    Given Alice registered two personal helpers and has the same notebook ID in two teams
    When Alice selects different helpers for each team and Alpha session
    Then each notebook workspace retains only its own helper choice
    And a legacy unqualified helper choice cannot leak into a team workspace

  Scenario: Connect chat and helper choice use the same private workspace as REST
    Given Alice has notebook base in Alpha and Beta session workspaces
    When Alice sends a Connect chat turn for Alpha using her current session
    And Alice selects a Connect helper for that workspace
    Then Alpha REST reads the new conversation and helper choice
    And Beta REST reads neither Alpha's turn nor its helper choice

  Scenario: Denied Connect chat never reaches the helper
    Given Alice has notebook base in Alpha and an available helper
    When a foreign member, revoked session, or missing notebook requests a Connect turn
    Then Aster refuses before calling the helper or appending a turn

  Scenario: Browser notebook actions stay in the selected team workspace
    Given Alice has notebook base in Alpha's session and personal workspaces
    When Alice opens the team notebook page and switches between Session and Personal
    Then the page identifies the selected workspace without accepting a Git branch from the browser
    And Save commits locally while a separate Sync action targets that workspace
    And chat and helper choice use the same team and workspace context
