@contract @flow-assistance
Feature: Use Aster from an authorized MCP client

  Scenario: Discover data without disclosing private context
    Then MCP discovery returns admitted metadata and excludes private history, endpoints, source and rows

  Scenario: Recheck each call
    Then only the selected cell revision and preview target are readable and expired sessions and redirects return no content

  Scenario: Draft monthly paid order counts from a published Cube view
    Then the monthly MCP draft keeps the paid segment and rejects unsupported grains and unpublished members

  Scenario: Page visible resources without crossing sessions
    Then discovery pages recheck the listing and reject foreign, stale or mismatched cursors

  Scenario: Run and edit only approved saved cells
    Then MCP runs the approved saved SQL once and saves only the reviewed edit against its original revision

  Scenario: Use a separate bearer for HTTP access
    Then MCP over HTTP authenticates every POST, rejects browser origins and rechecks the Aster session
