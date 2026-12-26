@contract @flow-notebooks
Feature: Explore the returned rows without repeating a query

  Scenario: Export a partial view
    Then a truncated result exports 12 visible CSV rows, 50 returned JSON rows and a partial chart without another query

  Scenario: Reopen a named view without storing rows
    Then only display settings and schema persist, SQL edits mark results stale and changed column types need remapping

  Scenario: Avoid misleading charts
    Then duplicate keys require aggregation and incompatible values prevent chart downloads

  Scenario: Sum null and literal series separately
    Then Sum draws separate bars and legend entries for NULL and the literal ∅ at the same X

  Scenario: Preserve large integers on both query paths
    Then CSV and JSON keep every BIGINT digit on both query paths and unsafe numeric charting is refused
