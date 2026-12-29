@contract @native @fixture @flow-compute @capability-connected-compute @module-lib.rs
Feature: Compute selection follows the browse catalog
  The fixture names stand-ins after their target engine. Only the bindings and grants govern this list.

  @test-connected_compute
  Scenario: List only compute connected to the selected catalog
    Given catalog "lake-a" is connected to engines "trino-a" and "spark-a"
    And catalog "lake-b" is connected only to engine "spark-b"
    And the caller is granted all three engines
    When the caller selects catalog "lake-a"
    Then the available compute choices are "trino-a" and "spark-a"
    And engine "spark-b" is not offered
