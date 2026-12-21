# Draft, unbound PL contract. Intended for server router and RPC tests plus engine policy fixtures.
@contract @unautomated
Feature: Terraform-managed Aster access

  Scenario: Admin inspects the active configuration
    Given Terraform policy "r7" for group "analysts" is active
    When an Admin opens the Admin tab
    Then the tab shows revision "r7" and the group's catalog, compute and AI rules
    And it offers no edit controls and displays no credentials
    And an attempt to change shared model grants through Aster is refused

  Scenario: A User sees usable resources without the policy
    Given Alice signs in as a User in group "analysts"
    And analysts can use catalog "sales" on "east" and AI model "summary"
    And Alice has no access to "payroll", "west" or model "finance"
    When Alice opens a notebook
    Then Alice can query authorized sales rows on "east" and request approved assistance from "summary"
    And the pickers omit "payroll", "west" and "finance"
    And no Admin tab appears and a direct policy request is denied

  Scenario: Saved choices cannot restore a removed grant
    Given Alice used "west" and "finance" under policy "r7"
    And active Terraform policy "r8" removed her grants for both
    When Alice retries both calls in her existing session with the saved identifiers
    Then neither the engine nor the model receives a request
    And restarting Aster with "r8" keeps both requests denied

  Scenario: Qualified SQL cannot bypass data policy
    Given Alice can query "sales" on "east" but cannot read "payroll"
    When Alice runs "SELECT * FROM payroll.hr.salaries" through "sales" on "east"
    Then the engine enforces Alice's restrictions and returns no payroll data

  Scenario: Restricted access requires an enforcing backend
    Given the only binding for restricted catalog "payroll" uses an unrestricted service identity
    When a caller requests a payroll query
    Then Aster refuses execution before submitting SQL

  Scenario: Stored grants have no authority over shared configuration
    Given a legacy database grant for "west" and no database shared model registration
    And active policy permits only "east" for "sales" and model "summary" for Alice
    When Alice requests catalog details and lists resources through HTTP and RPC
    Then "summary" is available and "west" and its health are absent
    And no engine endpoint or group rules appear in User responses
    And a direct query against "west" is denied

  Scenario: A missing policy cannot revive prior grants
    Given legacy grants exist and the required policy file is missing
    When Aster starts
    Then it does not become ready to serve protected requests

  Scenario: Membership changes take effect independently of Terraform releases
    Given Alice's only group grants Admin and access to "east"
    And Alice has an open session
    When the identity provider removes Alice from that group without a policy change
    Then her next request for Admin configuration is denied
    And her next query on "east" is refused before execution

  Scenario: An identity outage cannot authorize cached access
    Given Alice has a saved selection for "east" and a session with old group claims
    When current membership cannot be verified
    Then a new request to run on "east" is refused before execution

  Scenario: Admin inspection does not grant resource use
    Given Ada belongs only to the group that grants Admin
    When Ada opens the Admin tab
    Then Ada can inspect the active policy
    But a query on "east" and a chat with "summary" are both denied before dispatch

  Scenario: Group membership preserves complete catalog and target pairs
    Given Alice belongs to "sales-east" and "research-west"
    And both "east" and "west" are connected to both catalogs
    When Alice selects "sales"
    Then only "east" is offered and a direct request for "sales" on "west" is refused
    And Alice can still use "west" for "research"

  Scenario: Personal helpers obey the same model and action permissions
    Given Alice can only chat with "summary" at its approved destination
    And Alice has a private helper for that model at that destination
    When Alice chats using that helper
    Then the approved destination receives one chat request
    And generating SQL with that helper is denied before dispatch
    And a private helper pointing at a different destination cannot send the chat
    And Alice cannot run SQL without an explicit compute grant

  Scenario: Policy replacement keeps personal state separate
    Given Alice has a private preference and a recorded query under "r7"
    When Aster loads "r8" without Alice's former resource grants
    Then the preference and audit record remain stored
    And the preference cannot restore access

  Scenario: Access policy works independently of optional registries
    Given OIDC and current group lookup are configured with valid Terraform policy "r8"
    And the legacy shared model registry and team Git are disabled
    When Aster starts with healthy runtime stores
    Then an Admin can inspect "r8"
    And a User with an approved shared chat grant can chat without a database registration

  Scenario: A pending AI action loses authorization before confirmation
    Given Alice has a pending tool request in an authorized conversation
    When Alice loses permission for the action and confirms the request
    Then neither the tool nor the model receives a new request
