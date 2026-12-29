@contract @native @fixture @flow-assistance @capability-conversation-storage @module-conversations.rs
Feature: Delegate conversation storage independently of metadata

  @test-conversations::tests::postgres_delegation_persists_and_serializes_exchanges
  Scenario: Conversation storage can be delegated
    Given metadata and conversation storage use different PostgreSQL databases
    When Alice completes an exchange and the server reconnects
    Then the exchange is retained only in the conversation database
    And unrelated metadata tables are absent from that database
    When Alice deletes a migrated legacy conversation
    Then restarting storage does not restore the deleted history
