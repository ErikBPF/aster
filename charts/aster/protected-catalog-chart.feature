# Behavior contract: the chart exposes a protected catalog.
# Status: bound to tests/protected-catalog-chart.sh
# (`just protected-catalog-chart-check`).
@contract @native @flow-catalogs @capability-protected-catalog-chart @module-values.yaml
Feature: Protected catalog in the chart

  A catalog can be marked protected in chart values, so a deployment browses it
  with the signed-in user's token and no server credential. The render leaves
  the token and credential fields empty and sets the protected field.

  @test-catalog_default
  Scenario: The default chart leaves a catalog unprotected
    Given the chart renders with its defaults
    Then ASTER_CATALOGS carries no protected marker

  @test-catalog_no_credential
  Scenario: A protected catalog renders the protected field with no credential
    When the chart renders with the first catalog protected
    Then ASTER_CATALOGS marks that catalog protected
    And its token and credential fields stay empty
