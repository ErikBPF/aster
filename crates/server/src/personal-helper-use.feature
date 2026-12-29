@contract @native @flow-assistance @capability-personal-helper-use @module-ai.rs
Feature: Registration and SQL generation use only the caller’s own helpers

  Background:
    Given the server is running
    And subject "alice" is signed in with role "editor"

  @test-registration_rejects_encoded_path_separator
  Scenario: A helper name is a safe path segment
    When alice puts "../escape" to /api/llm
    Then the request is refused with 400

  @test-registration_refuses_embedded_credentials_without_persistence
  Scenario: A helper URL cannot carry credentials
    When alice puts a helper whose base URL contains a username and password
    Then the request is refused with 400
    And listing /api/llm does not contain that helper

  @test-legacy_url_credentials_block_generation_before_dispatch
  Scenario: Legacy URL credentials are not returned
    Given a previously saved helper URL contains a username and password
    When alice reads /api/llm
    Then neither credential appears in the response
    And generation refuses that helper before an upstream request

  @test-deleting_one_helper_keeps_the_other
  Scenario: Removing a helper
    Given alice has registered "lab-qwen" and "cloud"
    When alice deletes /api/llm/lab-qwen
    Then listing /api/llm reports only "cloud"

  @test-named_helper_returns_its_sql_and_uses_its_token
  Scenario: Generating SQL with a named helper
    Given alice has registered "lab-qwen" and "cloud"
    When alice posts a prompt to /api/ai with helper "cloud"
    Then the server calls the cloud endpoint's chat completions path with its token
    And the response carries the model's SQL as "sql"

  @test-personal_helpers_route_by_subject_and_name_without_exposing_tokens
  Scenario: Two users can use overlapping names without sharing destinations
    Given alice registers "alpha" and "beta" at distinct endpoints
    And bob registers "alpha" at the beta endpoint with a different model and token
    When alice generates with "alpha" and "beta" and bob generates with "alpha"
    Then each request reaches only its subject's selected endpoint with its model and token
    And replacing or deleting alice's "alpha" does not change bob's "alpha"

  @test-omitted_helper_uses_the_registered_endpoint
  Scenario: Generating SQL without naming a helper uses the first registered one
    Given alice has registered only "lab-qwen"
    When alice posts a prompt to /api/ai
    Then the server calls the lab-qwen endpoint

  @test-no_registered_endpoint_is_reported
  Scenario: Generating without any helper
    Given alice has registered no helper
    When alice posts a prompt to /api/ai
    Then the request is refused with 404 and mentions the missing endpoint

  @test-missing_personal_helper_reports_requested_name
  Scenario: An unregistered helper name is refused
    Given alice has registered only "lab-qwen"
    When alice posts a prompt to /api/ai with helper "missing"
    Then the request is refused with 404 and names "missing"

  @test-empty_helper_does_not_select_a_default
  Scenario: An explicit empty helper never selects a default
    Given alice has registered "lab-qwen"
    When alice posts a prompt to /api/ai with an empty helper name
    Then the request is refused with 400 before contacting the helper

  @test-viewer_cannot_spend_a_registered_token
  Scenario: Viewers cannot spend a token
    Given subject "bob" is signed in with role "viewer"
    And bob has registered "lab-qwen"
    When bob posts a prompt to /api/ai
    Then the request is refused with 403

  @test-standalone_prompts_get_independent_upstream_sessions
  Scenario: Legacy callers have independent standalone conversations
    When alice posts a prompt without a conversation identifier
    Then the upstream request receives a fresh random conversation identifier

  @test-browser_sessions_cannot_select_upstream_context
  Scenario: Browser requests cannot share upstream session state
    Given Alice registered one personal helper
    When she posts two prompts with the same x-opencode-session header
    Then each request receives its own upstream identifier distinct from the browser value
    And the upstream user agent identifies Aster
    And no browser cookies are forwarded

  @test-malformed_browser_session_is_not_forwarded
  Scenario: Invalid browser session headers cannot affect helper requests
    Given Alice registered one personal helper
    When she posts a prompt with an x-opencode-session value containing spaces
    Then the helper receives a valid server-generated identifier and the request succeeds
