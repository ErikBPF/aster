# Repository conventions are themselves a contract: these scenarios are executed
# by tests/repo-setup.sh, which `just ci` runs. They assert tooling wiring, not
# product behavior — anything that describes what aster does belongs in
# its owning crate.
@contract
Feature: Repository conventions and starting setup

  The toolchain, the gate, the local stacks and the chart are declared in the
  repository and validated, so a new contributor (or agent) inherits the same
  working environment instead of rediscovering it.

  Scenario: The toolchain is declared, not assumed
    Given there is no globally installed Rust toolchain to rely on
    Then devenv.yaml requests the rolling devenv nixpkgs input
    And devenv.nix provides cargo, rustc, rustfmt, clippy and just
    And rust-toolchain.toml pins the channel editors should use

  Scenario: One command is the gate
    When a contributor runs the gate
    Then it checks formatting, lints, tests, behavior contracts and the repository contract
    And the managed deployment check exercises policy generation, chart rendering and server startup
    And Chromium checks team workspace actions and AI registry permissions
    And the gate rejects missing, empty, skipped or swapped runner summaries
    And the devenv test entry point runs the same gate

  Scenario: The gate runs on every pull request and pushes to the default branch
    Then the test workflow runs the formatting, lint and test commands the gate runs
    And it runs on every pull request, not a path-filtered subset
    And it runs on a push only for the default branch, so a branch with a pull request open is not gated twice
    And it installs the build-time tools the runner image does not ship
    And it installs the browser the contract harness drives
    And it runs the same team workspace and AI registry browser checks as the local gate
    And it checks the managed deployment with Terraform before accepting the build
    And it restores the cargo cache before the gate and saves it whatever the outcome
    And it caches the compiled target, which only the default branch seeds
    And its target cache key is shared by the restore and the save, stays stable across lockfile-only releases and follows the toolchain
    And every action it uses is pinned to a full commit SHA
    And it cancels an in-flight run of the same ref

  Scenario: Behavior contracts sit next to their code
    Then every feature file declares a Feature and at least one Scenario
    And the inventory discovers contracts at crate roots, beside code and in legacy features directories
    And duplicate scenario titles within one feature fail the inventory check
    And repository conventions live under features/

  Scenario: The local stack is declared and starts
    Then docker-compose.yml defines postgres, the server and the controller
    And the compose file is valid YAML for the container engine
    And its default published ports bind to loopback
    And the server answers the health endpoint once the stack is up

  Scenario: The chart renders valid Kubernetes resources
    Then the chart declares Chart.yaml, values.yaml and values.schema.json
    And every rendered resource validates against the Kubernetes schemas
    And the values schema exposes a configurable image repository and accepts an immutable digest
    And the chart names no private registry

  Scenario: Published release artifacts declare their defaults
    Then the chart defaults to the Docker Hub image tagged for its version
    And the release workflow publishes that image and the OCI Helm chart on version tags
    And the release workflow publishes the image for linux/amd64 and linux/arm64 on native runners
    And the chart carries Artifact Hub metadata
    And the chart is not marked as an Artifact Hub pre-release
    And the local chart install overrides the image with the side-loaded local tag

  Scenario: Secrets never reach the repository or the values file
    Then no tracked *.secrets.json or .env file exists
    And the chart takes secrets from a Secret rather than values
