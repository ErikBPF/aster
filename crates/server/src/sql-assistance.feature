@contract @native @flow-assistance
Feature: Review SQL in the selected compute and data context
  @test-sql_assistance_uses_authorized_dialect_and_catalog
  Scenario: Ground notebook chat and explicit completion on the same target
    Given an analyst can use Trino, Spark and StarRocks for the sales schema
    When they ask about orders in chat or explicitly complete a cell
    Then the helper receives the chosen dialect, native catalog, schema and admitted order fields
    And an unavailable target produces no helper call

  @test-identifier_suggestions_use_selected_schema_without_model_calls
  Scenario: Complete an identifier without contacting a model
    Given the notebook has an authorized compute target and schema
    When the analyst requests columns of orders
    Then the editor offers order_id and sends no model request
