@contract @native @flow-compute @capability-spark-queries @implementation-lib.rs
Feature: Spark values and Connect endpoints retain their wire format

  @test-tests::spark_values_keep_their_type_on_the_wire
  Scenario: A Spark value keeps its type on the wire
    When a cell selects a null, a bool, an integer, a double, a string, a decimal and a list
    Then each value is carried as its JSON form
    And a decimal and a timestamp keep their text form rather than losing precision

  @test-tests::spark_endpoints_become_connect_connection_strings
  Scenario: An http endpoint becomes the client's connect string
    Given the engine endpoint is "http://spark-connect-aster:15002"
    Then the client connects with "sc://spark-connect-aster:15002"
    And an https endpoint asks for ssl
