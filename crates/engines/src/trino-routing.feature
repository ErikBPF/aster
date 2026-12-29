@contract @native @flow-compute @capability-engine-routing @implementation-lib.rs
Feature: Trino requests preserve the configured gateway and optional session headers

  @test-tests::routing_group_becomes_a_gateway_header
  Scenario: A routing group is passed to the gateway
    Given engine "adhoc" has routing group "adhoc"
    When a cell runs on engine "adhoc"
    Then the engine request carries header "X-Trino-Routing-Group: adhoc"

  @test-tests::standalone_omits_routing_group
  Scenario: An instance without a routing group sends no routing header
    Given engine "standalone" has no routing group
    When a cell runs on engine "standalone"
    Then the engine request carries no "X-Trino-Routing-Group" header

  @test-tests::catalog_and_schema_are_sent_only_when_asked_for
  Scenario: Catalog and schema travel only when the cell asks for them
    Given a cell asks for catalog "tpch" and schema "tiny" on engine "adhoc"
    Then the engine request carries header "X-Trino-Catalog: tpch"
    And the engine request carries header "X-Trino-Schema: tiny"

  @test-tests::a_foreign_next_uri_is_rerouted_to_the_configured_endpoint
  Scenario: A follow-up page is sent to the configured endpoint
    Given engine "adhoc" points at "http://gateway:8080"
    When the coordinator advertises a next page on its own address
    Then the follow-up request goes to "http://gateway:8080"
