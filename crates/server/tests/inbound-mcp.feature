@contract @flow-assistance
Feature: Use Aster from a local MCP client

  Scenario: Discover data without disclosing private context
    Then MCP discovery returns admitted metadata and excludes private history, endpoints, source and rows

  Scenario: Recheck each call
    Then only the selected cell revision and preview target are readable and expired sessions and redirects return no content

  Scenario: Draft monthly paid order counts from a published Cube view
    Then the monthly MCP draft keeps the paid segment and rejects unsupported grains and unpublished members

  Scenario: Page visible resources without crossing sessions
    Then discovery pages recheck the listing and reject foreign, stale or mismatched cursors
