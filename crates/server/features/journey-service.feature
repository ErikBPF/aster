@contract @journey @flow-service
Feature: Keep the service reachable while protecting private resources
  Scenario: A gateway serves health checks while anonymous catalog access requires login
    Given the server is mounted at "/aster"
    When the health endpoint is requested
    Then the response status is 200
    When the catalog page is requested under the mount
    Then the response status is 303
    And the response location is "/aster/login"
