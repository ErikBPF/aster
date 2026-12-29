@contract @native @tooling @flow-compute @capability-disposable-stack @component-devspace.yaml
Feature: Share backend infrastructure between development and end-to-end tests

  @test-e2e_backends
  Scenario: Supply the dependencies for real engine probes
    When DevSpace renders the local profile
    Then development and tests share the backend pipeline
    And the backend pipeline supplies storage, catalog, seed data, gateway and compute without deploying Aster
