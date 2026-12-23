@contract @journey @flow-notebooks
Feature: Keep a notebook across clients
  Scenario: An editor saves in one client and resumes in another
    Given the server is running with the notebook directory on a git repository
    When "alice" saves a notebook "sales" with one cell "SELECT 42"
    Then the response carries the commit revision
    When subject "alice" opens notebook "sales"
    Then the notebook has one cell whose SQL is "SELECT 42"
    When subject "bob" with role "viewer" saves notebook "sales"
    Then the response status is 403
    When subject "alice" opens notebook "sales"
    Then the notebook has one cell whose SQL is "SELECT 42"
