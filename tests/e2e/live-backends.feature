@contract @native @e2e @flow-compute @capability-live-backends @module-run.sh
Feature: Live compute backends
  Run with just e2e compute on a fresh DevSpace stack.

  Background:
    Given the disposable local cluster is reachable through its private context
    And port-forwards answer for Trino Gateway, Spark Connect and StarRocks
    And an Aster server is running with all three engines

  @test-compute_trino
  Scenario: A cell runs on Trino through the gateway
    When subject "alice" runs "select count(*) as n from tpch.tiny.orders" on engine "trino-gw"
    Then the response carries a column "n"
    And the response carries one row

  @test-compute_spark
  Scenario: A cell runs on the Spark cluster
    When subject "alice" runs "select explode(sequence(1, 3)) as n" on engine "spark-live"
    Then the response carries a column "n"
    And the response carries three rows

  @test-compute_starrocks
  Scenario: A cell runs on StarRocks over the FE HTTP SQL API
    When subject "alice" runs "select 1 as n" on engine "starrocks"
    Then the response carries a column "n"
    And the response carries one row

  @test-compute_routing
  Scenario: The routing group reaches the gateway
    When subject "alice" runs "select 1" on engine "trino-gw"
    Then the response carries one row
    And the gateway lists exactly one active backend in routing group "lab"

  @test-compute_fallback
  Scenario: An absent routing group falls back instead of refusing
    When a client posts "select 1" to the gateway with routing group "absent"
    Then the gateway answers from the default routing group

  @test-compute_refusal
  Scenario: A subject without a grant is refused and the refusal is audited
    When subject "bob" runs "select 1" on engine "trino-gw"
    Then the response is a refusal naming the missing grant
    And the audit trail lists a failed attempt for subject "bob"

  @test-compute_audit
  Scenario: The live runs are audited
    When subject "alice" runs queries on all engines
    Then the audit trail lists a successful attempt on engine "trino-gw"
    And the audit trail lists a successful attempt on engine "spark-live"
    And the audit trail lists a successful attempt on engine "starrocks"
