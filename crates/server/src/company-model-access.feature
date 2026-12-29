@contract @native @flow-assistance @capability-company-model-access @module-shared_models.rs
Feature: Authorize assistance before contacting company models

  @test-ungranted_company_model_receives_no_assistance_requests
  Scenario: Company model ACLs govern use
    Given an administrator registered company model "company-sql"
    And Alice has no applicable grant for that model
    When Alice attempts assistance with "company-sql"
    Then the model endpoint receives no request
