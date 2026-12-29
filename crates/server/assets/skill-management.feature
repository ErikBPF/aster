@contract @native @flow-assistance @capability-skill-management @module-app.js
Feature: Manage saved skills and private drafts in the AI workspace

  @test-browser_registers_inert_skill
  Scenario: A user registers a non-executable skill from the AI tab
    Given Alice is signed in
    When Alice registers skill "sql-review" with instructions and reference files
    Then the AI tab lists the registered skill and its version
    And registering or using the skill does not execute bundled code

  @test-browser_skill_import_preserves_private_draft
  Scenario: A portable skill import remains an unsaved private draft
    Given Alice has a local JSON package with a SKILL.md and nested text references
    When Alice imports the package in the AI workspace
    Then she can review its name, description and files before saving
    And package ownership, sharing and revision counters are not imported
    And unsafe paths and file-directory collisions are refused

  @test-browser_skill_load_preserves_new_edits
  Scenario: Loading a version cannot overwrite newer editor changes
    Given Alice is editing a skill while a version load is pending
    When Alice changes the instructions before the response arrives
    Then her newer instructions remain in the editor

  @test-browser_export_uses_saved_skill
  Scenario: Export uses the selected saved version
    Given Alice selected version "1" and has unsaved edits
    When Alice exports the selected version
    Then the package contains saved version "1" content
    And it does not contain her unsaved edits or access grants

  @test-browser_skill_library_actions
  Scenario: Skill library exposes explicit management actions
    Given an owned skill with multiple immutable versions
    When the owner opens the skill library
    Then Edit opens the current editable version
    And Edit includes saved version history and opens historical versions read-only
    And Permissions opens the current skill sharing controls
    And a user without edit permission cannot use Edit

  @test-browser_skill_asset_editor
  Scenario: Edit manages content, reference assets and version history together
    Given an owned skill with saved versions
    When the owner chooses Edit
    Then content, reference files, version history and Delete are available on that screen
    And a reference file has a file name, an optional folder and a package-path preview
    And a new reference file defaults to the references folder
    And existing root and nested package paths are preserved

  @test-browser_skill_file_navigation
  Scenario: File navigation reflects package folders without numbered field labels
    Given a skill contains files in nested folders including matching basenames
    When the owner opens Edit
    Then the file navigator groups folders and displays each file by its basename
    And full package paths distinguish files for assistive technology
    And File name, Folder and File content labels have no numeric suffix
    And Add file is inside the navigator
    And saving preserves the selected file and its draft content
    And file selection retains keyboard focus and the layout fits a narrow screen

  @test-browser_skill_package_validation
  Scenario: Import validates text and metadata before replacing an unsaved draft
    Given a user has unsaved skill edits
    When an import contains malformed UTF-8, invalid Unicode, whitespace-only name or oversized metadata
    Then import reports a validation error and preserves the draft
    And metadata limits are measured in UTF-8 bytes like the server

  @test-browser_skill_export_waits_for_read
  Scenario: Export waits for the requested saved version
    Given a different skill version is still loading
    Then Export version is disabled until the selected version is available
    And the exported JSON contains that saved version rather than unsaved edits

  @test-browser_compact_assistant_controls
  Scenario: Conversation controls leave room for the message
    Given a notebook or cell conversation has available skills and tools
    Then the message and Send remain visible in the composer
    And Attach, Skills and Tools open compact popovers with active counts
    And skills and tools can be searched without changing their selection
    And Escape closes a popover and returns focus without closing the chat
    And attached context can be reviewed and removed before sending
    And exact skill versions and tool confirmations retain their existing behavior
