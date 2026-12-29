@contract @native @flow-compute @capability-engine-routing @module-lib.rs
Feature: Cells use the configured engine and caller identity

  @test-tests::starrocks_http_query
  Scenario: A StarRocks cell uses the FE HTTP SQL API
    Given engine "starrocks" is configured with catalog "default_catalog"
    When a cell runs on engine "starrocks"
    Then the request goes to "/api/v1/catalogs/default_catalog/sql"
    And the response's newline-delimited JSON becomes columns and rows

  @test-tests::trino_passthrough_uses_current_token
  Scenario: A protected Trino cell sends the signed-in user's provider token
    Given protected Trino delegation is configured in "passthrough" mode
    And a verified session carries an unexpired access token
    When a cell runs on the protected engine
    Then the request carries that token as "Authorization: Bearer"
    And an expired or missing token refuses before the request

  @test-tests::protected_trino_and_spark_refuse_without_backend_delegation
  Scenario: Missing delegated identity fails closed
    Given the selected engine cannot establish the caller's authenticated data identity
    When the caller submits a query
    Then execution is refused
    And no shared privileged credential is used as a fallback
