@contract @flow-compute @catalog-routing @capability-catalog-query-admission @module-lib.rs
Feature: A query requires a connection between its catalog and its granted engine

  Scenario: Refuse a disconnected engine even when the request bypasses the UI
    Given the server runs with engine "trino-a" and catalog "lake-a"
    And engine "spark-b" is registered without a catalog binding
    And subject "alice" is granted engine "spark-b"
    When subject "alice" queries "spark-b" in browse catalog "lake-a"
    Then the response status is 403
    And the error identifies a disconnected engine
    And the engine was not called
    And a refused audit event is recorded for subject "alice"
    And the latest audit event names browse catalog "lake-a"
    When subject "alice" queries "trino-a" in browse catalog "lake-a"
    Then the response status is 200
    And the request is forwarded to the engine
