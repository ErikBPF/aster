@contract @native @flow-service @capability-managed-deployment @implementation-server-deployment.yaml
Feature: A server restart selects exactly one policy revision

  @test-pinned_policy
  Scenario: Changed bytes cannot reuse the previous pin
    Given legacy installations omit managed access entirely
    When the policy changes
    Then the server mounts a different immutable policy read-only with its matching SHA-256
    And an empty, incomplete or mismatched policy fails rendering
