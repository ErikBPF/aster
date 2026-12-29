# Bound by tests/getting-started.py via just getting-started-check and ci.
# Exercises the real getting-started recipe with stubbed phase commands, not a
# running cluster or container engine.
@contract @native @tooling @flow-service @capability-getting-started @module-justfile
Feature: Getting started runs each phase and stops on failure

  @test-getting_started_order
  Scenario: Run setup and the browser gate in order
    Given the getting-started recipe is run with stubbed phase commands
    When every phase succeeds
    Then stack-bootstrap sim, sim-setup and sim-e2e run in order
    And the browser gate sim-e2e is required

  @test-getting_started_failure
  Scenario: Stop on a failed phase without running later phases
    Given a stubbed getting-started phase exits nonzero
    When getting-started runs
    Then the recipe exits nonzero
    And no later phase runs
