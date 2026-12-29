@contract @native @flow-notebooks @capability-notebook-context @module-lib.rs
Feature: Notebook context

  @test-legacy_saves_preserve_notebook_context
  Scenario: Context survives storage and older clients
    Given a notebook selects warehouse and sales.eu
    When it is saved and reopened through Git, REST or RPC
    Then its notebook context remains warehouse and sales.eu
    And an older client omitting context preserves that saved pair
    And explicit empty context clears the pair

  @test-notebook_context_controls_execution_and_audit
  Scenario: Notebook query scope is authoritative
    Given a notebook selects warehouse and sales.eu
    When a notebook query omits catalog and schema
    Then the saved pair reaches query execution and audit
    And conflicting request context is refused before execution
    And an explicitly empty notebook catalog refuses execution
