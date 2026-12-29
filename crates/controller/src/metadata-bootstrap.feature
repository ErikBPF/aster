@contract @native @flow-service @fixture @capability-metadata-bootstrap @module-main.rs
# Bound by tests/metadata-bootstrap.sh against PostgreSQL and both binaries.
Feature: Start the controller and server on an empty metadata database
  @test-metadata_bootstrap
  Scenario: Both writers wait for the same schema transaction
    Given a metadata initializer holds the existing advisory lock on an empty database
    When the server and controller start together
    Then both wait without creating grants
    And after release the server initializes and the controller mirrors the mock engine
