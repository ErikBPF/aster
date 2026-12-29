@contract @native @flow-notebooks @capability-working-state @module-lib.rs
Feature: Working state

  @test-restore_working_state
  Scenario: A subject reads back the state it wrote
    Given subject "alice" is signed in as editor
    When alice records notebook "sales" cell "c2" engine "trino-local"
    Then reading the state returns notebook "sales" and cell "c2"

  @test-working_state_is_private
  Scenario: State is private to the subject
    Given subject "alice" is signed in as editor
    And subject "bob" is signed in as editor
    When alice records notebook "sales" cell "c1" engine "trino-local"
    Then reading the state as bob returns no notebook

  @test-working_state_requires_identity
  Scenario: A caller with no session cannot read or write state
    When an anonymous caller reads or writes the state
    Then the response is 403

  @test-working_state_starts_empty
  Scenario: A subject with nothing recorded reads an empty state
    Given subject "carol" is signed in as editor
    Then reading the state returns no notebook
