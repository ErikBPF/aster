@contract @native @flow-catalogs
# Adapter test in tests/catalog_quality.rs::lineage_anchors_only_direct_table_edges
Feature: OpenMetadata table lineage
  @test-lineage_anchors_only_direct_table_edges
  Scenario: Read one hop of actual provider lineage
    Given a provider graph contains direct and unrelated edges
    When I inspect a table
    Then only direct table edges anchored to the requested entity are returned
