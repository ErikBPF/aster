@contract @native @fixture @flow-catalogs @flow-compute @capability-registered-delta-reads @module-lib.rs
Feature: A Polaris generic registration is independent of Delta read access
  This provider check uses Spark 3.5.6 and Delta 3.3.1. It does not exercise
  Aster's Spark Connect route or grant an engine permission to read Delta.

  @test-registered_delta_rows
  Scenario: Prove registered Delta data can be read by a connected compatible engine
    Given a Delta fixture is registered as a Polaris generic table
    And a connected engine has a verified compatible Delta client and data access
    When the engine resolves the registered table and reads its data
    Then the returned rows equal the independently defined fixture
    And the evaluation records the engine and client versions used

  @test-registered_delta_unreadable
  Scenario: Registration success is not reported as data-query success
    Given generic-table registration and lookup succeed
    And the compatible Delta engine cannot read the fixture
    When the evaluation result is recorded
    Then registration is reported separately from the failed data-query check
    And the evaluation does not report end-to-end Delta support
