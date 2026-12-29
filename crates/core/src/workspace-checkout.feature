@contract @native @flow-notebooks @capability-workspace-checkout @module-workspace.rs
Feature: Drafts and explicit Pull preserve work on an authorized branch

  @test-gitstore::draft_tests::notebooks_share_one_authorized_checkout_branch
  Scenario: Notebooks in one checkout share its active branch
    Given Alice has selected branch "alice/analysis" in checkout "analytics"
    When Alice creates notebooks "sales" and "costs"
    Then both notebooks belong to branch "alice/analysis" in checkout "analytics"
    And neither notebook is created outside an authorized branch

  @test-gitstore::draft_tests::autosave_and_commit_leave_upstream_unchanged
  Scenario: Autosave does not publish or commit a draft
    Given Alice has a notebook on an authorized working branch
    When Alice edits its SQL and autosave completes
    Then her draft can be reopened with the edited SQL
    And the branch commit and GitHub branch are unchanged
    When Alice explicitly commits the notebook
    Then its edited SQL is in a local commit
    And GitHub remains unchanged until Alice explicitly pushes

  @test-gitstore::draft_tests::clean_pull_refreshes_notebook_and_revision
  Scenario: Clean Pull refreshes the notebook
    Given Alice's checkout and editor have no pending changes
    And its upstream contains every local commit and a new notebook change
    When Alice requests Pull
    Then the branch fast-forwards to the upstream commit
    And the notebook shows the updated content and content revision

  @test-gitstore::draft_tests::divergent_pull_requires_external_resolution
  Scenario: Pull preserves divergent local work
    Given Alice's branch and its upstream each contain a different new commit
    When Alice requests Pull
    Then Aster reports that external resolution is required
    And her local branch and notebook contents are unchanged

  @test-gitstore::draft_tests::dirty_pull_retains_notebook_draft
  Scenario: Pull preserves uncommitted notebook changes
    Given Alice has an uncommitted notebook draft
    And the upstream branch has advanced
    When Alice requests Pull
    Then Aster refuses to replace her draft
    And the local branch and draft contents are unchanged
