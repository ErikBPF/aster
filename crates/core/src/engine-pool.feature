@contract @native @flow-compute @capability-engine-pool @module-config.rs
Feature: Engine pool configuration

  @test-config::tests::parses_an_engine_pool_with_routing_groups
  Scenario: A pool is configured as a compact list
    Given ASTER_ENGINES is "adhoc;trino;http://gw:8080;adhoc,etl;trino;http://gw:8080;etl"
    Then two engines are registered
    And engine "adhoc" has routing group "adhoc"
    And engine "etl" has routing group "etl"
