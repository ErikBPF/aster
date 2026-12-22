@contract @flow-assistance @managed-access
Feature: Personal helpers respect managed access

  Scenario: Personal helpers obey the same model and action permissions
    Given Alice can only chat with "summary" at its approved destination
    And Alice has a private helper for that model at that destination
    When Alice chats using that helper
    Then the approved destination receives one chat request
    And generating SQL with that helper is denied before dispatch
    And a private helper pointing at a different destination cannot send the chat
    And Alice cannot run SQL without an explicit compute grant
