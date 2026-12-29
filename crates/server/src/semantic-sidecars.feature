@contract @native @flow-catalogs @capability-semantic-sidecars @module-odcs_intake.rs
Feature: Distinguish declared contract fields from unadmitted schema descriptions

  @test-unadmitted_sidecar_measures_are_not_runtime_semantics
  Scenario: Semantic description artifacts do not imply runtime support
    Given a schema offers a semantics.yaml with explicit contract object associations
    When its semantics have not been admitted by an implemented input path
    Then the product does not advertise those definitions as loaded or executable
