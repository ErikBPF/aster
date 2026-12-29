@contract @native @flow-catalogs @capability-catalog-discovery @module-app.js
Feature: Discovering catalogs in the navigation rail

  Background:
    Given the caller is signed in as an editor
    And catalog "polaris-local" is registered

  # docs/plans/catalog-navigation-ip.md S4 uses lazy disclosure and a shareable URL.
  @test-catalog_page_selects_namespaces
  Scenario: The catalog page lists visible catalogs and loads namespaces on expansion
    When the browser requests "/catalog"
    Then the page names catalog "polaris-local" before listing its namespaces
    When the caller expands the catalog and selects each namespace
    Then the detail pane and URL identify the selected catalog and namespace

  @test-catalog_page_reports_outage
  Scenario: An unreachable catalog reports its error instead of failing the page
    Given the catalog endpoint is unreachable
    When the browser requests "/catalog"
    Then the response is 200
    And the rail marks the catalog unavailable without a stack trace
