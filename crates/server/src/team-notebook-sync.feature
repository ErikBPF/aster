# GitHub repositories are represented by disposable bare Git remotes.
# The team router owns branch selection. Promotion and credentials are external.
@contract @flow-notebooks @team-sync
Feature: Team Sync publishes only the authenticated owner's notebook branch

  Scenario: A personal branch starts at the team default branch
    Given Alice has verified membership in a team with a configured repository and default branch
    And Alice has no personal branch in that repository
    When Alice starts a notebook session
    Then Aster creates her authorized branch from the team default branch
    And another user cannot sync that branch through Aster

  Scenario: Promotion requires a separate pull request
    Given Alice synchronized her personal branch
    When Alice saves and synchronizes another notebook change
    Then the team default branch is unchanged
    And promotion requires a separate pull request

  Scenario: A remotely synchronized notebook is independently recoverable
    Given a caller is authorized for a configured notebook repository and branch
    When the caller saves and successfully synchronizes a notebook
    Then an independent checkout of the intended GitHub branch has the same notebook content
    And the reported synchronized revision matches the remote commit

  Scenario: Remote failure does not masquerade as synchronized success
    Given a notebook has been committed locally
    And its GitHub remote cannot be updated
    When synchronization is attempted
    Then the notebook is not reported as synchronized
    And its local committed content remains recoverable

  Scenario: Personal sessions do not overwrite each other's branches
    Given Alice and Bob use the same team notebook repository
    And each session has a distinct authorized branch
    When Alice and Bob save and synchronize different content for notebook "sales"
    Then each branch contains its session's own notebook content
    And neither synchronization changes the other branch

  Scenario: Team configuration selects the repository and base branch
    Given team Alpha and team Beta configure different GitHub repositories and default branches
    And Alice has verified membership in team Alpha only
    When Alice starts a session and synchronizes her personal branch
    Then Aster creates that branch from team Alpha's configured default branch
    And only team Alpha's configured repository changes

  Scenario: Only a designated team maintainer changes its Git target
    Given Alice is a verified maintainer of team Alpha
    And Bob is an ordinary member of team Alpha
    When Alice configures team Alpha's repository and default branch
    Then that configuration is saved for team Alpha
    When Bob attempts to change team Alpha's Git target
    Then Aster refuses without changing the configuration

  Scenario: Another team's maintainer cannot change this team's Git target
    Given Carol is a verified maintainer of team Beta only
    When Carol attempts to change team Alpha's Git target
    Then Aster refuses without changing the configuration

  Scenario: Unknown team membership cannot select a GitHub target
    Given the caller has no verified membership in a configured team
    When the caller requests notebook synchronization with a team or repository parameter
    Then Aster refuses without choosing a default repository
    And no GitHub write is made

  Scenario: Application installation access does not authorize another user's branch
    Given the GitHub application can write the shared team repository
    And Alice is not authorized to write Bob's personal session branch
    When Alice requests synchronization to Bob's branch
    Then no GitHub write is made for that request
