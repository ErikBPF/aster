@contract @native @tooling @flow-compute @capability-disposable-stack @implementation-run.sh
Feature: Keep disposable cluster changes private

  @test-e2e_cleanup
  Scenario: Preserve failure and remove only the run's cluster
    Given a developer already has a Kubernetes context
    When the new context is wrong or a probe fails
    Then the launcher fails and deletes only its generated profile
    And it leaves the original kubeconfig untouched
