@contract @native @flow-compute
# Adapter test in src/lib.rs::preview_bounds
Feature: Bounded preview on explicitly supported engines
  @test-tests::preview_bounds
  Scenario: Restrict sample reads
    When a verified Trino preview is prepared
    Then the session limits scan bytes and runtime
    And unprotected Trino cannot serve previews

  @test-tests::starrocks_preview_bounds
  Scenario: Delegate a bounded Polaris sample to StarRocks
    Given a protected single-schema target and a verified caller
    When the server requests a preview
    Then StarRocks receives the caller credential, a five-second deadline and a lake partition limit
    And no more than 50 rows and 1 MiB of response data are accepted
