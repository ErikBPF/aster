@contract @flow-compute @flow-assistance @managed-access
Feature: Revoked grants remain revoked across router restarts

  Scenario: Saved choices cannot restore a removed grant
    Given Alice used "west" and "finance" under policy "r7"
    And active Terraform policy "r8" removed her grants for both
    When Alice retries both calls in her existing session with the saved identifiers
    Then neither the engine nor the model receives a request
    And restarting Aster with "r8" keeps both requests denied

  Scenario: A pending AI action loses authorization before confirmation
    Given Alice has a pending tool request in an authorized conversation
    When Alice loses permission for the action and confirms the request
    Then neither the tool nor the model receives a new request
