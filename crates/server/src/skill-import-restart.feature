@contract @native @fixture @flow-assistance @capability-skill-import-restart @module-skills.rs
Feature: Keep imported skill content after restarting the server

  @test-skill_import_restart
  Scenario: An exported package imports as a new private skill
    Given a saved historical skill version with nested reference files
    When the user exports that version and imports its JSON
    Then import creates an unsaved private draft without ownership, grants or source identity
    And explicitly saving creates a different skill at version one
    And its instructions and reference files remain available after restart
