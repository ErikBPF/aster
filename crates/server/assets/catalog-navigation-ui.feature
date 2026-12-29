@contract @flow-catalogs @capability-catalog-navigation-ui @module-app.js
Feature: Catalog navigation workspace

  Scenario: The lateral tree drives the detail pane
    Then the rail lists visible catalogs, schemas, child schemas and tables, replaces empty toggles with a message and opens Details, Docs, History and Permissions for a table

  Scenario: A deep link reaches a table at any nesting depth
    Then a nested table URL expands each ancestor schema and selects the table in the detail pane

  Scenario: Details and permissions stay honest
    Then table details show format, location and observed columns and permissions show bound engines and grant states without raw credentials

  Scenario: Markdown docs are editable and versioned
    Given the server is running with engine "trino-local" registered
    And subject "alice" has a visible catalog "polaris-local" with schema "default" and table "orders"
    And the catalog asset repository is empty
    When Alice saves catalog docs for table "orders" with "# Orders"
    Then the history contains a commit by "alice"
    And after saving, the preview renders sanitized Markdown and Mermaid, History lists that commit and older revisions open read-only

  Scenario: Images are the only assets
    Given the server is running with engine "trino-local" registered
    And subject "alice" has a visible catalog "polaris-local" with schema "default" and table "orders"
    And the table asset directory contains "diagram.png" and "notes.txt"
    When Alice selects catalog "polaris-local" schema "default" table "orders"
    Then the image gallery renders the listed PNG without offering the text file

  Scenario: Search and menu controls
    Then searching orders lists matching tables, selection opens the table and hiding the rail expands the detail pane until the menu restores its previous state

  Scenario: Deep links restore the selected entity
    Then a URL naming the catalog, schema and table expands the tree and selects that table in the detail pane

  Scenario: Branch controls collapse and recover from discovery failures
    Then collapsing hides schemas and announces the closed state, reopening shares pending discovery and retry loads failed schemas without a page reload

  Scenario: Late responses cannot change a newer selection
    Then late detail, history and save responses preserve the new table and tab and an offline save shows the error without losing the draft
