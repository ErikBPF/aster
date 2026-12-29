@contract @native @flow-compute @capability-spark-queries @module-lib.rs
Feature: Spark engine availability and request validation

  @test-tests::a_spark_catalog_request_is_refused_before_connecting
  Scenario: A catalog request is refused before connecting
    Given a cell asks for catalog "hive" on engine "spark-live"
    Then the engine is refused because Spark has no catalog switching yet

  @test-tests::spark_health_tracks_endpoint_reachability
  Scenario: An unreachable cluster degrades instead of failing the server
    Given the Spark Connect endpoint is not reachable
    Then the engine health is "unavailable"
