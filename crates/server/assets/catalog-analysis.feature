@contract @flow-catalogs
Feature: Inspect a visible table before starting an analysis

  Scenario: A table exposes a bounded preview and recorded lineage on demand
    Then a requested partial sample, upstream and downstream tables and a notebook draft require no notebook execution

  Scenario: Carry an exact reference across the notebook handoff
    Then loading the suggested contract rechecks the exact object without storing a document or rows in the notebook

  Scenario: Inspect declared field rules alongside drift
    Then the catalog shows key, classification, required, type and quality declarations separately from observations for matched, missing and unmapped properties
