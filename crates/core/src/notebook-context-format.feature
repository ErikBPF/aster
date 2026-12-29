@contract @native @flow-notebooks @capability-notebook-context @implementation-notebook.rs
Feature: Notebook context format

  @test-notebook::tests::notebook_context_survives_json_and_git_without_changing_cells
  Scenario: New context is not silently erased by an older binary
    Given a notebook has explicit notebook context
    When it is serialized
    Then the file uses notebook format v3 with a JSON context header
    And the current reader still accepts v1 and v2 notebooks
