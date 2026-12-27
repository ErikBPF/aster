{ pkgs, lib, config, inputs, ... }:

{
  dotenv.enable = true;

  # prost-build and connectrpc-build look for protoc on PATH, and need its
  # bundled include tree to resolve google/protobuf imports.
  env.PROTOC = "${pkgs.protobuf}/bin/protoc";
  env.PROTOC_INCLUDE = "${pkgs.protobuf}/include";

  # Headless Chromium can stall before its first frame on hosts with GPU drivers.
  env.ASTER_BROWSER_EXECUTABLE = pkgs.writeShellScript "aster-test-chromium" ''
    exec ${pkgs.chromium}/bin/chromium --use-gl=disabled "$@"
  '';

  packages = [
    # rust toolchain: pinned by the declared devenv, not by a host install
    pkgs.cargo
    pkgs.rustc
    pkgs.rustfmt
    pkgs.clippy
    pkgs.rust-analyzer

    # proto codegen: prost and connectrpc-build shell out to protoc
    pkgs.protobuf

    # workflows and glue
    pkgs.git
    pkgs.gnutar
    pkgs.just
    pkgs.opentofu
    pkgs.jq
    pkgs.curl
    pkgs.openssl
    pkgs.ripgrep
    pkgs.shellcheck
    (pkgs.python3.withPackages (ps: [ ps.playwright ps.pyyaml ]))

    # containers
    pkgs.podman
    pkgs.docker-compose

    # local kubernetes loop
    pkgs.kubectl
    pkgs.kubernetes-helm
    pkgs.kubeconform
    pkgs.devspace
    pkgs.minikube
  ];

  enterShell = ''
    echo "=== aster — git-backed SQL notebooks ==="
    echo "  rust:  $(cargo --version 2>/dev/null)"
    echo "  helm:  $(helm version --short 2>/dev/null)"
    echo "  just:  $(just --version 2>/dev/null)"
    echo "  try:   just ci | just compose-up | just chart-lint"
  '';

  # `devenv test` is the gate CI runs; it delegates to the justfile so the
  # recipes stay the single source of truth.
  enterTest = ''
    just ci
  '';
}
