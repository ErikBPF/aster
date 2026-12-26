@contract @flow-assistance
Feature: Review explicit SQL completion

  Scenario: Switch engines mid-completion
    Then a delayed SQL suggestion leaves the changed target and edited cell intact without running
