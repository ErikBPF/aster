@contract @native @flow-catalogs
# Binding: catalog_quality::published_views
Feature: Published semantic views
  @test-published_views
  Scenario: Distinguish a published view from its base cube
    Given Sales is published as a view alongside the private Orders cube
    When I browse the views namespace
    Then Sales is listed only under views and retains measures, dimensions and segments
