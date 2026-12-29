@contract @native @flow-service @capability-controller-startup @module-main.rs
Feature: The controller needs a metadata database

  @test-controller_requires_database_url
  Scenario: The controller refuses to start without a metadata database
    Given DATABASE_URL is unset
    When the controller starts
    Then it exits with an error naming DATABASE_URL
