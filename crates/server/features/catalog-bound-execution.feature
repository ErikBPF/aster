# Draft behavior contract from the 2026-09-22 user clarification.
# Unbound: planned server router bindings and local catalog/compute E2E.
@contract @unautomated
Feature: Catalog-bound compute and data access
  A selected catalog determines the data context and connected compute choices.
  Changing catalog providers must not retain an incompatible execution target.

  Scenario: A direct Delta storage path cannot bypass data policy
    Given the caller successfully read an allowed Delta fixture through a connected engine
    And storage policy denies the caller access to "s3://denied-prefix/orders"
    When the caller queries "delta.`s3://denied-prefix/orders`" on that engine
    Then the authoritative backend denies the data access
    And no denied Delta rows are returned

  Scenario: Protected Spark requires proxy identity and isolated backend access
    Given Alice and Bob have the same Aster engine grant for protected Spark
    And an authenticating gRPC proxy binds each request to the verified caller
    And Spark's catalog and storage policy permits Alice but denies Bob
    When each caller reads the same connected Delta table through Aster
    Then Alice receives the independently seeded rows
    And Bob receives a backend data denial
    And Bob cannot reuse Alice's Spark session or storage credential
    And Bob's direct object request is denied under Bob's effective storage identity
