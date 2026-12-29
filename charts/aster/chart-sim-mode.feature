# Behavior contract: the simulation switches the chart exposes.
# Status: bound to tests/chart-sim-mode.sh (`just chart-sim-mode-check`).
@contract @native @flow-service @capability-chart-sim-mode @module-values.yaml
Feature: Simulation switches for a plain-HTTP engine

  A StarRocks engine on a non-HTTPS endpoint cannot keep a protected binding
  unless the server runs in simulation mode, and the metadata policy needs the
  same switch. The chart exposes both, off by default, and refuses the metadata
  policy without simulation mode so the failure lands at render time instead of
  as a CrashLoopBackOff.

  @test-simulation_default
  Scenario: The default chart runs neither simulation switch
    Given the chart renders with its defaults
    Then the server carries no ASTER_SIM_MODE
    And the server carries no ASTER_ALLOW_PROTECTED_METADATA

  @test-simulation_only
  Scenario: Simulation mode alone reaches the server
    When the chart renders with simulation mode enabled
    Then the server carries ASTER_SIM_MODE with value 1
    And the server carries no ASTER_ALLOW_PROTECTED_METADATA

  @test-simulation_metadata
  Scenario: Both switches reach the server
    When the chart renders with simulation mode and the metadata policy enabled
    Then the server carries ASTER_SIM_MODE with value 1
    And the server carries ASTER_ALLOW_PROTECTED_METADATA with value 1

  @test-metadata_requires_simulation
  Scenario: The metadata policy without simulation mode is refused at render time
    When the chart renders with the metadata policy but no simulation mode
    Then the render fails
