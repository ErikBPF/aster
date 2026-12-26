@contract @flow-catalogs
Feature: Build a semantic query without running it

  Scenario: Review monthly published counts
    Then the monthly count draft references only the selected view members and paid segment without execution
