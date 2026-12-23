@contract @flow-service @flow-compute @flow-assistance @managed-access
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

  Scenario: Stored grants have no authority over shared configuration
    Given a legacy database grant for "west" and no database shared model registration
    And active policy permits only "east" for "sales" and model "summary" for Alice
    When Alice requests catalog details and lists resources through HTTP and RPC
    Then "summary" is available and "west" and its health are absent
    And no engine endpoint or group rules appear in User responses
    And a direct query against "west" is denied

  Scenario: Membership changes take effect independently of Terraform releases
    Given Alice's only group grants Admin and access to "east"
    And Alice has an open session
    When the identity provider removes Alice from that group without a policy change
    Then her next request for Admin configuration is denied
    And her next query on "east" is refused before execution

  Scenario: Admin inspection does not grant resource use
    Given Ada belongs only to the group that grants Admin
    When Ada opens the Admin tab
    Then Ada can inspect the active policy
    But a query on "east" and a chat with "summary" are both denied before dispatch
