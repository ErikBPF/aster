@contract @native @flow-catalogs @capability-catalog-provider-health @module-lib.rs
Feature: Unreachable metadata providers stay visible to authorized callers

  @test-cube_unreachable
  Scenario: An unreachable Cube degrades without killing the server
    Given a cube catalog named "cube-local" pointed at a Cube deployment
    And "alice" is signed in as an editor
    And the Cube deployment is not reachable
    When "alice" lists the catalogs
    Then "cube-local" reports health "unavailable"
    And the catalog page shows the error without a stack trace

  @test-openmetadata_unreachable
  Scenario: An unreachable OpenMetadata degrades without killing the server
    Given an openmetadata catalog named "om-local" pointed at an OpenMetadata deployment
    And "alice" is signed in as an editor
    And the OpenMetadata deployment is not reachable
    When "alice" lists the catalogs
    Then "om-local" reports health "unavailable"
    And the catalog page shows the error without a stack trace
