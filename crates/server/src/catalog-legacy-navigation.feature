@contract @flow-catalogs @legacy-navigation
Feature: Legacy catalog namespace navigation

  Scenario: Legacy namespace names remain navigable
    Given a visible catalog returns schema "sales" using its legacy namespace name
    When Alice selects schema "sales" in the catalog workspace
    Then the detail request succeeds and names schema "sales"
