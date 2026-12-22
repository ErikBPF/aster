# Behavior contract: the metadata migrations where the schema is not public.
# Status: bound to tests/db-schema-search-path-postgres.sh (`just db-search-path-check`).
@contract @native
Feature: Metadata schema resolved through the search path

  A deployment may keep its tables in a schema of its own and hold no right to
  public; the platform's PostgreSQL module creates exactly that. The migrations
  must resolve their own tables through the role's search path, never through an
  explicit `public` qualifier, or startup fails with a permission error.

  Scenario: The registration is carried over without access to public
    Given a role whose schema is its own and which cannot use public
    And an llm_configs registration in that schema
    When the helper migration runs
    Then it completes without a permission error
    And the registration becomes the default helper
    And llm_configs is retired
