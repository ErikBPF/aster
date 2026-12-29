# Repository conventions for the server image build. Bound by
# tests/docker-image.sh, which `just ci` runs. These assert the wiring, not the
# layer cache itself: proving reuse needs a container engine, and that evidence
# (a cold build, a source-only rebuild, and a negative control with the guard
# removed) is recorded with the change that introduced the split.
@contract @native @tooling @flow-service @capability-docker-image @module-Dockerfile.server
Feature: Server image build

  The build once copied the manifests, the protos, every crate and the
  migrations in one step and then compiled, so any source edit invalidated the
  whole dependency compile. It now splits into a dependency layer keyed on the
  manifests and a source layer that recompiles only the workspace crates. The
  split, and the guard that keeps it honest, must survive.

  @test-docker_dependency_layer
  Scenario: The dependency graph compiles before the sources are copied
    Then every workspace member contributes its manifest to the dependency layer
    And the dependency layer builds the server and the controller from stubs
    And it is built before the crates are copied wholesale

  @test-docker_source_guard
  Scenario: The source layer is never served by a stale stub
    Then the copied sources and migrations are touched before the workspace build
    And the touch is part of the same build step it protects

  @test-docker_runtime_layer
  Scenario: The cache is the layer, not a buildkit mount
    Then the build declares no cache mount
    And the runtime stage still copies the server and the controller
