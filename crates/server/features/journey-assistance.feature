@contract @journey @flow-assistance
Feature: Ask for help without leaking restricted metadata
  Scenario: A prompt names a visible and an unbound catalog
    Given Alice can browse orders but hidden has no compute binding
    When Alice asks her notebook helper to explain orders and hidden
    Then the helper receives the orders schema without restricted metadata
    And the hidden catalog was never contacted
