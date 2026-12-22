@contract
Feature: Navigable catalog workspace

  The catalog page is a lateral tree over the same authorized inventory. Each
  selected entity has details, Git-backed docs, history and effective
  permissions. Docs are Markdown and every save is a local Git commit.

  Background:
    Given the server is running with engine "trino-local" registered
    And subject "alice" has a visible catalog "polaris-local" with schema "default" and table "orders"

  Scenario: The lateral tree expands catalogs, schemas and tables
    When Alice opens the catalog tree
    Then the tree lists catalog "polaris-local"
    When Alice expands catalog "polaris-local"
    Then the tree lists schema "default"
    When Alice expands schema "default"
    Then the tree lists table "orders"

  Scenario: A namespace expands into its child namespaces and its tables
    Given subject "alice" has a nested catalog "polaris-nested"
    When Alice opens the catalog tree
    Then the tree lists catalog "polaris-nested"
    When Alice expands catalog "polaris-nested"
    Then the tree lists schema "sales"
    When Alice expands schema "sales"
    Then the tree lists schema "sales.eu"
    And the tree lists table "orders"
    When Alice expands schema "sales.eu"
    Then the tree lists table "regional_orders"

  Scenario: A leaf namespace has no child namespaces
    Given subject "alice" has a nested catalog "polaris-nested"
    When Alice opens the catalog tree
    And Alice expands catalog "polaris-nested"
    And Alice expands schema "sales"
    And Alice expands schema "sales.eu"
    Then the tree lists no child namespaces
    And the tree lists table "regional_orders"

  Scenario: Search index contains nested tables
    When Alice opens the catalog search index
    Then the search index includes table "orders"

  Scenario: A nested namespace detail is visible
    Given subject "alice" has a nested catalog "polaris-nested"
    When Alice expands catalog "polaris-nested"
    And Alice expands schema "sales"
    When Alice selects catalog "polaris-nested" schema "sales.eu"
    Then the detail names namespace "sales.eu"

  Scenario: Search index contains tables in nested namespaces
    Given subject "alice" has a nested catalog "polaris-nested"
    When Alice opens the catalog search index
    Then the search index includes table "regional_orders"

  Scenario: The recursive index stops at the documented depth
    # The all=true tree feeds the browser search index, so it documents a depth
    # boundary: the top level plus eight expansions. Level nine is listed and
    # its children are never requested.
    Given subject "alice" has a catalog "polaris-deep" nested 12 levels deep
    When Alice opens the catalog search index
    Then the search index includes namespace "n1.n2.n3.n4.n5.n6.n7.n8.n9"
    And no child namespace listing was requested for level 9

  Scenario: A table detail shows metadata and effective permissions
    When Alice selects catalog "polaris-local" schema "default" table "orders"
    Then the detail names table "orders"
    And the detail lists the observed columns
    And the permissions name bound engine "trino-local" as granted
    And the permissions do not expose a raw binding secret

  Scenario: A catalog document is edited and versioned
    Given the catalog asset repository is empty
    When Alice saves catalog docs for table "orders" with "# Orders"
    Then the document has a revision
    And the history contains a commit by "alice"
    When Alice saves catalog docs for table "orders" with "# Orders v2"
    Then the document has a new revision
    When Alice saves catalog docs for table "orders" with the first revision
    Then the save is refused as a conflict
    When Alice reads the first revision
    Then the returned Markdown is "# Orders"

  Scenario: Entities absent from the visible inventory are refused
    Given the catalog asset repository is empty
    And Alice expands catalog "polaris-local"
    And the table asset directory contains "diagram.svg" and "notes.txt"
    When Alice requests detail for missing table "missing"
    Then the call fails as permission denied
    When Alice tries to save docs for missing table "missing" with "# hidden"
    Then the call fails as permission denied
    When Alice reads docs for missing table "missing"
    Then the call fails as permission denied
    When Alice requests asset for missing table "missing" named "diagram.svg"
    Then the request is refused with permission denied

  Scenario: Only images are served as table assets
    Given the table asset directory contains "diagram.svg" and "notes.txt"
    When Alice requests asset "diagram.svg"
    Then the response is an image
    When Alice requests asset "notes.txt"
    Then the request is refused
