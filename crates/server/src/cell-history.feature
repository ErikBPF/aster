@contract @native @flow-assistance @capability-cell-history @module-conversations.rs
Feature: Keep cell conversation history separate and bounded

  @test-cell_conversations_are_scoped_to_their_cell
  Scenario: The cell conversation cannot read other conversations
    Given a notebook conversation whose saved history contains "quarterly revenue"
    And another cell "q2" whose conversation contains "sandwich recipe"
    When Alice asks the conversation of cell "q1" anything
    Then the helper request for cell "q1" contains neither "quarterly revenue" nor "sandwich recipe"
    And the saved history of cell "q1" is separate from the notebook conversation and from cell "q2"

  @test-oversized_cell_prompt_never_creates_an_exchange
  Scenario: An oversized cell prompt is refused
    Given a cell conversation prompt longer than 8192 characters
    When Alice sends it
    Then the server refuses it and no exchange is saved

  @test-cell_context_includes_sql_without_implicit_contract_material
  Scenario: Cell context includes SQL and admitted schema without implicit contract material
    Given a loaded data contract and an admitted catalog table named "orders"
    When Alice sends the SQL of cell "q1" with a question about orders
    Then the helper receives that cell SQL and the admitted orders schema
    And the helper receives no implicit contract description or semantic model
