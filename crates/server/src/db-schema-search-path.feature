@contract @native @fixture @flow-service @capability-db-schema-search-path @module-store.rs
Feature: Metadata schema resolved through the search path

  @test-schema_search_path
  Scenario: The registration is carried over without access to public
    Given a role whose schema is its own and which cannot use public
    And an llm_configs registration in that schema
    When the helper migration runs
    Then it completes without a permission error
    And the registration becomes the default helper
    And llm_configs is retired
