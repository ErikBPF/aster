@contract @flow-assistance
Feature: Review a catalog table question before sending
  Scenario: Review a table question in the notebook
    Then the catalog question opens for review without model contact or execution

  Scenario: Switch targets during session creation
    Then a changed target stops the pending question before transmission

  Scenario: Edit a cell during session creation
    Then the assistant receives no changed cell SQL before review
