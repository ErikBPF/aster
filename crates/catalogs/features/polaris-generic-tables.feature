@contract @unautomated
Feature: Polaris generic-table validation for Delta
  Generic table registration is distinct from Iceberg table metadata and from
  actual Delta data access. The evaluation reports each capability separately.

  Scenario: Unsupported format capability is visible
    Given a catalog-connected engine has no validated Delta support
    When the caller selects a registered Delta table
    Then Aster does not advertise that engine as able to query the table
    And a direct unsupported execution request is refused
