@contract @native @fixture @flow-compute @capability-spark-queries @module-lib.rs
Feature: Spark as a compute backend

  The disposable Spark 4.1.3 fixture exercises the HTTP query route and Spark Connect.

  Background:
    Given a Spark Connect engine "spark-live" is registered

  @test-spark_rows
  Scenario: A SQL statement returns columns and rows
    When a cell runs "select 1 as one, 'a' as letter" on engine "spark-live"
    Then the result has columns "one" and "letter"
    And the result has one row

  @test-spark_native_types
  Scenario: Spark types become readable column types
    When a cell runs "select 1 as one, 1.5 as half, 'a' as letter, true as flag" on engine "spark-live"
    Then column "one" has type "int"
    And column "half" has type "decimal(2,1)"
    And column "letter" has type "string"
    And column "flag" has type "boolean"

  @test-spark_double
  Scenario: Explicit DOUBLE remains a double
    When a cell runs "select cast(1.5 as double) as half" on engine "spark-live"
    Then column "half" has type "double" and its value is numeric

  @test-spark_cap
  Scenario: A row cap truncates the result instead of failing
    Given a cell asks for at most 2 rows
    When a cell runs "select explode(sequence(1, 5)) as n" on engine "spark-live"
    Then the result has 2 rows
    And the result is marked truncated

  @test-spark_error
  Scenario: A Spark error is returned as an engine error, not a panic
    When a cell runs "select * from missing_table" on engine "spark-live"
    Then the engine fails with an error mentioning the statement
