@contract @native @tooling @flow-compute @capability-disposable-stack @module-justfile
Feature: Provision one local end-to-end environment

  @test-e2e_select
  Scenario: Select a real backend suite
    When a developer chooses compute, catalog or benchmark
    Then the launcher provisions a new local cluster and runs only the selected suite
    And an unknown suite cannot start a cluster
