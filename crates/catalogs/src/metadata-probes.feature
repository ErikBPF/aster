@contract @native @flow-catalogs @capability-catalog-provider-health @implementation-transport.rs
Feature: Classifying responses to metadata health probes

  @test-reachable_provider_errors_still_degrade_health
  Scenario: A response with invalid metadata or a failing HTTP status is degraded
    Given Cube returns an invalid model and OpenMetadata replies with HTTP 503
    When the server probes their health
    Then both providers report health "degraded"
