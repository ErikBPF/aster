@contract @native @flow-assistance @capability-session-groups @module-state.rs
Feature: Session records preserve the verified group list

  @test-state::tests::session_roundtrip_preserves_verified_groups_and_accepts_old_records
  Scenario: Legacy records cannot invent group membership
    When the server decodes old and group-aware session records
    Then old records have no verified provenance or groups
    And stored groups survive a round trip
