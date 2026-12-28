@contract @flow-assistance @capability-personal-helper-registration @module-ai.rs
Feature: Personal helpers belong to the editor who registered them
  The legacy registry lists destinations and models for their owner.
  Managed access applies additional model and action grants.

  Background:
    Given the server is running
    And subject "alice" is signed in with role "editor"

  Scenario: Registering several helpers
    When alice puts "lab-qwen" to /api/llm/lab-qwen with a base url, a model and a token
    And alice puts "cloud" to /api/llm/cloud with a base url, a model and a token
    Then listing /api/llm reports "cloud" and "lab-qwen"
    And each entry names its base url and model

  Scenario: The token is never returned
    Given alice has registered "lab-qwen" with token "secret-token"
    When alice reads /api/llm
    Then the response names the base url and model
    And the response contains no token

  Scenario: Another subject's helper of the same name is invisible
    Given alice has registered "lab-qwen"
    And subject "bob" is signed in with role "editor"
    When bob reads /api/llm
    Then the response lists no helpers
