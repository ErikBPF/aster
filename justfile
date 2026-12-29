# aster workflows. Recipes are the single source of truth: CI, devenv's
# `enterTest`, and humans all call into this file.
#
# devenv provides the whole toolchain locally, so `just ci` needs nothing else.
# The `just remote-*` recipes are an optional way to offload a build over ssh.
default:
    @just --list

root := justfile_directory()
dev_image := "aster-dev:latest"
host := env_var_or_default("ASTER_BUILD_HOST", "")
remote := "devenv shell --"
container_engine := env_var_or_default("CONTAINER_ENGINE", `command -v podman >/dev/null 2>&1 && echo podman || echo docker`)
chart := "charts/aster"
sim_example := root + "/examples/starrocks-authentik-polaris"

# Local validation stack: minikube on build-host, driven by devspace.
# Dev-only; platform-gitops stays the authoritative
# deployment for the shared cluster.
minikube_profile := env_var_or_default("ASTER_MINIKUBE_PROFILE", "aster")
kube_context := env_var_or_default("ASTER_KUBE_CONTEXT", "aster")
stack_memory := env_var_or_default("ASTER_STACK_MEMORY", "65536")
stack_cpus := env_var_or_default("ASTER_STACK_CPUS", "12")

# ---------------------------------------------------------------- local build
# Inside devenv these run against the declared toolchain; `docker-*` variants
# exist for hosts without devenv.

check:
    cargo check --workspace --all-targets

test:
    bash tests/check-bdd.sh cargo test --workspace

fmt:
    cargo fmt --all

format-check:
    cargo fmt --all -- --check

clippy:
    cargo clippy --workspace --all-targets -- -D warnings

lint: clippy

build-dev:
    {{container_engine}} build -f docker/Dockerfile.dev -t {{dev_image}} .

docker-check: build-dev
    {{container_engine}} run --rm -v {{root}}:/app -v aster-cargo-target:/app/target -v aster-cargo-registry:/usr/local/cargo/registry -w /app {{dev_image}} cargo check --workspace --all-targets

docker-test: build-dev
    {{container_engine}} run --rm -v {{root}}:/app -v aster-cargo-target:/app/target -v aster-cargo-registry:/usr/local/cargo/registry -w /app {{dev_image}} bash tests/check-bdd.sh cargo test --workspace

docker-clippy: build-dev
    {{container_engine}} run --rm -v {{root}}:/app -v aster-cargo-target:/app/target -v aster-cargo-registry:/usr/local/cargo/registry -w /app {{dev_image}} cargo clippy --workspace --all-targets -- -D warnings

# ------------------------------------------------------------------- contracts

# Check repository contracts plus both legacy and colocated crate contracts.
features:
    #!/usr/bin/env bash
    set -euo pipefail
    roots=(crates docker tests/e2e)
    for dir in features charts/aster terraform/access-policy; do
      if [[ -d "$dir" ]]; then roots+=("$dir"); fi
    done
    for dir in "${roots[@]}"; do
      [[ -d "$dir" && ! -L "$dir" && ! -L "${dir%/*}" ]] || { echo "invalid feature root: $dir"; exit 1; }
    done
    mapfile -d '' files < <(find . -maxdepth 1 -type f -iname '*.feature' -print0)
    mapfile -d '' -O "${#files[@]}" files < <(find "${roots[@]}" \
      \( -name .terraform -o -path charts/aster/charts \) -prune -o -type f -iname '*.feature' -print0)
    [[ ${#files[@]} -gt 0 ]] || { echo "no .feature files found"; exit 1; }
    fail=0
    for f in "${files[@]}"; do
      grep -q '^Feature:' "$f" || { echo "missing Feature: in $f"; fail=1; }
      grep -q 'Scenario' "$f" || { echo "no Scenario in $f"; fail=1; }
    done
    [[ $fail -eq 0 ]] && echo "features OK: ${#files[@]} file(s)"

# Rebuild the linked architecture inventory without running the scenarios.
bdd-map:
    ASTER_WRITE_BDD_INDEX=1 cargo test --workspace --test behavior_map

bdd-explore: bdd-map
    python3 docs/behavior-explorer.py

# Exercise module rules and cross-module journeys without CLI tag filters.
bdd:
    bash tests/check-bdd.sh cargo test --workspace --tests

bdd-fixtures:
    cargo build --locked --workspace --bin aster-server --bin aster-controller
    python3 tests/bdd-fixtures.py

# Completion requires binding every case, including the legacy inventory.
bdd-complete:
    #!/usr/bin/env bash
    set -euo pipefail
    if [[ -s tests/bdd-backlog.txt ]]; then
      echo "Missing Gherkin bindings in $(wc -l < tests/bdd-backlog.txt) files. See docs/behavior-index.md." >&2
      exit 1
    fi
    just bdd
    just bdd-tooling
    just bdd-fixtures
    just e2e starrocks
    just e2e compute
    just e2e catalog
    just e2e benchmark
    just managed-deployment-validation

# Run each repository check once and compare all checkpoints with the index.
bdd-tooling:
    #!/usr/bin/env bash
    set -euo pipefail
    report=$(mktemp)
    trap 'rm -f "$report"' EXIT
    just repo-check e2e-check local-stack-context-check getting-started-check chart-lint docker-image-check | tee "$report"
    bash tests/check-tooling.sh "$report"

# Run one disposable DevSpace suite. No ambient cluster required.
e2e suite="starrocks":
    #!/usr/bin/env bash
    set -euo pipefail
    CONTAINER_ENGINE={{quote(container_engine)}} bash tests/e2e/run.sh {{quote(suite)}}

# Verify deployment wiring without contacting a cluster.
e2e-check:
    #!/usr/bin/env bash
    set -euo pipefail
    python3 -B tests/e2e/check.py


# Binding for repo-setup.feature: tooling assertions run by the gate.
repo-check: features
    bash tests/repo-setup.sh

# Binding for local-stack-context.feature; no native cluster clients run.
local-stack-context-check:
    #!/usr/bin/env bash
    set -euo pipefail
    python3 -B tests/local-stack-context.py

# Binding for getting-started.feature; no cluster or containers run.
getting-started-check:
    #!/usr/bin/env bash
    set -euo pipefail
    python3 -B tests/getting-started.py

# Binding for charts/aster/chart-sim-mode.feature; renders the chart only.
chart-sim-mode-check:
    #!/usr/bin/env bash
    set -euo pipefail
    bash tests/chart-sim-mode.sh

# Binding for charts/aster/protected-catalog-chart.feature; renders the chart only.
protected-catalog-chart-check:
    #!/usr/bin/env bash
    set -euo pipefail
    bash tests/protected-catalog-chart.sh

# Binding for docker/docker-image.feature; Dockerfile wiring only, so it needs
# no container engine. The layer-reuse evidence needs one and lives with the
# change that introduced the split.
docker-image-check:
    #!/usr/bin/env bash
    set -euo pipefail
    bash tests/docker-image.sh

# Binding for crates/server/src/db-schema-search-path.feature; disposable Postgres.
db-search-path-check:
    #!/usr/bin/env bash
    set -euo pipefail
    bash tests/db-schema-search-path-postgres.sh

# Binding for docs/provider-matrix.md: every port is classified there and every
# selection site refuses an unknown provider name.
providers-check:
    bash tests/provider-matrix.sh

# ------------------------------------------------------------------ aggregates

ci: format-check lint test team-browser-validation ai-registry-browser bdd-tooling providers-check managed-deployment-validation chart-sim-mode-check protected-catalog-chart-check
    @echo "CI GREEN (fmt + clippy + tests + browser checks + features + repo + providers + local context + getting started + managed deployment + chart sim mode + protected catalog chart + docker image + chart)"

# Release gate: everything CI checks plus a packaged chart in dist/.
release-check: ci chart-package
    @echo "RELEASE READY (ci + chart package in dist/)"

# Explicit context prevents the benchmark demo from changing a default cluster.
benchmark-backend-up:
    #!/usr/bin/env bash
    set -euo pipefail
    [[ "${ASTER_KUBE_CONTEXT:-}" == aster-demo ]] || { echo 'isolated demo context required' >&2; exit 1; }
    kubeconform -strict -summary k8s/benchmark/trino.yaml
    kubectl --context "$ASTER_KUBE_CONTEXT" -n aster apply -f k8s/benchmark/trino.yaml
    kubectl --context "$ASTER_KUBE_CONTEXT" -n aster rollout restart deployment/benchmark-trino
    kubectl --context "$ASTER_KUBE_CONTEXT" -n aster rollout status deployment/benchmark-trino --timeout=300s

benchmark-bundle-check:
    #!/usr/bin/env bash
    set -euo pipefail
    python3 tests/benchmark-bundle.py contracts/benchmark-catalog
    cargo test --locked -p aster-server --test benchmark_bundle

benchmark-demo-e2e:
    #!/usr/bin/env bash
    set -euo pipefail
    [[ $(hostname -s) == build-host ]] || { echo 'Build-host only' >&2; exit 1; }
    python3 tests/benchmark-demo-browser.py

trino-catalog-check:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo test --locked -p aster-catalogs --test trino_catalog
    echo TRINO_CATALOG_OK

trino-benchmark-live:
    #!/usr/bin/env bash
    set -euo pipefail
    : "${ASTER_BENCHMARK_TRINO:?set the isolated Trino endpoint}"
    cargo test --locked -p aster-catalogs --test trino_benchmark_live -- --ignored
    echo TRINO_BENCHMARK_LIVE_OK

benchmark-ui-check:
    #!/usr/bin/env bash
    set -euo pipefail
    python3 tests/benchmark-ui-browser.py

benchmark-notebooks-check:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo test --locked -p aster-server --test notebook_ownership
    cargo test --locked -p aster-core --lib notebook::tests
    echo BENCHMARK_NOTEBOOKS_OK

# Existing isolated Authentik release only; registration contains no published secrets.
benchmark-deploy digest:
    #!/usr/bin/env bash
    set -euo pipefail
    [[ "${ASTER_KUBE_CONTEXT:-}" == aster-demo ]] || { echo 'isolated demo context required' >&2; exit 1; }
    : "${ASTER_DEMO_REGISTRATION:?set the existing demo registration path}"
    [[ '{{digest}}' =~ ^sha256:[0-9a-f]{64}$ ]]
    just benchmark-bundle-check
    plugins=$(mktemp -d)
    trap 'rm -rf "$plugins"' EXIT
    mkdir -p "$plugins/aster-benchmark"
    chmod +x k8s/benchmark/post-render.py
    cat > "$plugins/aster-benchmark/plugin.yaml" <<EOF
    apiVersion: v1
    type: postrenderer/v1
    name: aster-benchmark
    version: 0.1.0
    runtime: subprocess
    runtimeConfig:
      platformCommand:
        - command: {{root}}/k8s/benchmark/post-render.py
    EOF
    export HELM_PLUGINS="$plugins"
    helm --kube-context "$ASTER_KUBE_CONTEXT" template aster charts/aster -n aster -f k8s/benchmark/values.yaml --set image.digest='{{digest}}' --post-renderer aster-benchmark | kubeconform -strict -summary
    helm --kube-context "$ASTER_KUBE_CONTEXT" upgrade aster charts/aster -n aster -f k8s/benchmark/values.yaml --set image.digest='{{digest}}' --post-renderer aster-benchmark --wait --timeout 10m
    kubectl --context "$ASTER_KUBE_CONTEXT" -n aster rollout status deployment/aster-server --timeout=300s

# Pinned mock fixtures and table-granular admission; no deployment/Cube execution.
odcs-mock-fixture-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    [[ "$(hostname -s)" == build-host ]] || { echo 'Build-host only' >&2; exit 1; }
    python3 tests/odcs-offline-validation.py mock_catalog_bundle mock_bundle_covers_catalog_and_preserves_pinned_sources
    cargo test --locked -p aster-server --test odcs_intake
    cargo test --locked -p aster-server --test catalog_inventory mock_table_grants_do_not_disclose_siblings -- --exact

odcs-catalog-quality-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    [[ $(hostname -s) == build-host ]] || { echo 'S6 verification requires Build-host' >&2; exit 1; }
    adapters="$(mktemp)"
    credentials="$(mktemp)"
    bdd="$(mktemp)"
    trap 'rm -f "$adapters" "$credentials" "$bdd"' EXIT
    cargo test -p aster-catalogs --test catalog_quality 2>&1 | tee "$adapters"
    cargo test -p aster-server --test catalog_credentials 2>&1 | tee "$credentials"
    cargo test -p aster-server --test contracts -- --tags @odcs-s6-bound 2>&1 | tee "$bdd"
    python3 tests/odcs-s6-report.py "$adapters" "$credentials" "$bdd"
    just polaris-generic-adapter-validation
    just providers-check
    just catalog-routing-validation
    # S5 transitively verifies S1/S2/S3/S7, full CI and isolated Compose cleanup.
    just odcs-ai-context-validation
    just odcs-compose-smoke s6
    printf '%s\n' 'odcs-catalog-quality-validation OK'

odcs-inventory-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    [[ $(hostname -s) == build-host ]] || { echo 'S8 verification requires Build-host' >&2; exit 1; }
    rust="$(mktemp)"
    bdd="$(mktemp)"
    trap 'rm -f "$rust" "$bdd"' EXIT
    cargo test -p aster-server --test catalog_inventory -- --list >"$rust"
    for name in physical_inventory_admission unselected_inventory_context_is_not_disclosed inventory_unknown_and_unauthorized_are_indistinguishable inventory_uses_one_current_identity_snapshot inventory_nested_semantic_annotations_are_detected mock_table_grants_do_not_disclose_siblings; do grep -Fx "$name: test" "$rust"; done
    cargo test -p aster-server --test catalog_inventory 2>&1 | tee "$rust"
    cargo test -p aster-server --test contracts -- --tags @odcs-s8-bound 2>&1 | tee "$bdd"
    python3 tests/odcs-s8-report.py "$rust" "$bdd"
    just odcs-catalog-quality-validation
    just odcs-compose-smoke s8
    printf '%s\n' 'odcs-inventory-validation OK (query-target authorization not implemented)'

odcs-ai-context-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    [[ $(hostname -s) == build-host ]] || { echo 'S5 verification requires Build-host' >&2; exit 1; }
    rust="$(mktemp)"
    bdd="$(mktemp)"
    trap 'rm -f "$rust" "$bdd"' EXIT
    bash tests/odcs-s5-postgres.sh cargo test -p aster-server --test odcs_ai_context -- --test-threads=1 2>&1 | tee "$rust"
    cargo test -p aster-server --test contracts -- --tags @odcs-s5-bound 2>&1 | tee "$bdd"
    python3 tests/odcs-s5-report.py "$rust" "$bdd"
    just ai-registration-validation
    just conversation-postgres
    # S7 transitively runs conversation-browser, S3/S2/S1, full CI and their Compose controls.
    just odcs-catalog-ui-validation
    just odcs-compose-smoke s5
    printf '%s\n' 'odcs-ai-context-validation OK'

# Run the server on this host (the Keycloak recipe in the README needs it, since
# the issuer the browser sees must be the one discovery returns).
run:
    cargo run -p aster-server

# ------------------------------------------------------------------- containers

build:
    {{container_engine}} build -f docker/Dockerfile.server -t aster-server:local .

build-tui:
    {{container_engine}} build -f docker/Dockerfile.tui -t aster-tui:local .

compose-up:
    {{container_engine}} compose up -d --build

compose-down:
    {{container_engine}} compose down

compose-logs:
    {{container_engine}} compose logs -f server controller

# ------------------------------------------------------------------------- helm

# Render the chart and validate the result; the ecosystem has no helm-unittest,
# so kubeconform is the render gate.
chart-lint:
    #!/usr/bin/env bash
    set -euo pipefail
    chart={{chart}}
    kubeconform() {
        nix shell nixpkgs#kubeconform -c kubeconform -strict -summary "$@"
    }
    expect_fail() {
        local why=$1
        shift
        if helm template aster "$chart" "$@" >/dev/null 2>&1; then
            echo "$why" >&2
            exit 1
        fi
    }
    helm_home=$(mktemp -d)
    trap 'rm -rf "$helm_home"' EXIT
    export HELM_CONFIG_HOME="$helm_home/config" HELM_CACHE_HOME="$helm_home/cache" HELM_DATA_HOME="$helm_home/data"
    helm repo add valkey https://valkey.io/valkey-helm/ >/dev/null
    helm dependency build "$chart"
    helm lint --strict "$chart"
    helm template aster "$chart" | kubeconform
    helm template aster "$chart" --set server.workspaces.enabled=true \
      --set server.identity.kind=oidc --set server.identity.issuer=https://id.example.invalid \
      --set server.identity.userUuidClaim=aster_user_uuid \
      --set server.identity.clientSecretSecretName=workspace-oidc \
      --set server.workspaces.secretName=workspace-settings \
      --set server.workspaces.policyConfigMap=workspace-policy | kubeconform
    helm template aster "$chart" --set ingress.enabled=true \
      --set ingress.className=nginx --set ingress.host=aster.example.invalid \
      --set ingress.tls[0].secretName=aster-tls --set ingress.tls[0].hosts[0]=aster.example.invalid \
      --set server.identity.kind=oidc --set server.identity.issuer=https://id.example.invalid \
      --set server.identity.clientSecretSecretName=aster-oidc \
      --set server.identity.redirectUri=https://aster.example.invalid/callback | kubeconform
    # A multi-segment mount must reach the env var, both probes and the Ingress path.
    multi_segment=$(helm template aster "$chart" --set server.basePath=/a/b \
      --set ingress.enabled=true --set ingress.className=nginx --set ingress.host=aster.example.invalid \
      --set ingress.path=/a/b \
      --set server.identity.kind=oidc --set server.identity.issuer=https://id.example.invalid \
      --set server.identity.clientSecretSecretName=aster-oidc \
      --set server.identity.redirectUri=https://aster.example.invalid/a/b/callback)
    printf '%s' "$multi_segment" | kubeconform
    for want in 'value: "/a/b"' 'path: "/a/b/readyz"' 'path: "/a/b/healthz"' '- path: /a/b'; do
        grep -Fq -- "$want" <<<"$multi_segment" || { echo "multi-segment base path missing: $want" >&2; exit 1; }
    done
    helm template aster "$chart" --set metrics.serviceMonitor.enabled=true \
      --set metrics.serviceMonitor.labels.release=kube-prometheus-stack | kubeconform -skip ServiceMonitor
    helm template aster "$chart" --set networkPolicy.enabled=true \
      --set 'networkPolicy.ingressNamespaces={ingress-nginx}' \
      --set 'networkPolicy.metricsNamespaces={monitoring}' \
      --set metrics.serviceMonitor.enabled=true | kubeconform -skip ServiceMonitor
    helm template aster "$chart" --set persistence.enabled=false | kubeconform
    helm template aster "$chart" --set postgres.enabled=false \
      --set database.host=db.example.invalid --set secrets.existingSecret=aster-database | kubeconform
    helm template aster "$chart" --set secrets.existingSecret=aster-existing | kubeconform
    helm template aster "$chart" --set postgres.persistence.subPath=pgdata | kubeconform
    helm template aster "$chart" --set-string postgres.persistence.subPath=2026 | kubeconform
    expect_fail "server.replicas > 1 is unsupported" --set server.replicas=2
    expect_fail "external database requires database.host and secrets.existingSecret" --set postgres.enabled=false
    expect_fail "valkey auth requires an existing state secret" --set valkey.auth.enabled=true
    expect_fail "ingress requires an OIDC client secret" --set ingress.enabled=true \
      --set server.identity.kind=oidc --set server.identity.issuer=https://id.example.invalid
    expect_fail "ingress requires a non-localhost callback" --set ingress.enabled=true \
      --set server.identity.kind=oidc --set server.identity.issuer=https://id.example.invalid \
      --set server.identity.clientSecretSecretName=aster-oidc
    without_assets=$(helm template aster "$chart" --set catalogAssets.enabled=false)
    if grep -Fq "catalog-assets" <<<"$without_assets"; then
        echo "catalogAssets.enabled=false must not render catalog asset resources" >&2
        exit 1
    fi

# Package the chart for a release; the dependency is vendored into the archive.
chart-package:
    #!/usr/bin/env bash
    set -euo pipefail
    helm repo add valkey https://valkey.io/valkey-helm/ --force-update >/dev/null
    helm dependency build {{chart}}
    mkdir -p dist
    helm package {{chart}} --destination dist

chart-diff:
    helm template aster {{chart}}

# Install the chart into the minikube cluster with the side-loaded image. The
# engine and catalog pools must point at endpoints reachable from the namespace.
chart-install: require-minikube
    #!/usr/bin/env bash
    set -euo pipefail
    helm repo add valkey https://valkey.io/valkey-helm/ --force-update >/dev/null
    helm dependency build {{chart}}
    helm upgrade --install aster {{chart}} --namespace aster --create-namespace \
      --kube-context {{quote(kube_context)}} --wait --timeout 5m \
      --reset-then-reuse-values \
      --set image.repository=aster-server --set image.tag=local

chart-uninstall: require-minikube
    #!/usr/bin/env bash
    set -euo pipefail
    helm uninstall aster --namespace aster --kube-context {{quote(kube_context)}} --ignore-not-found

# ------------------------------------------------------- local stack (minikube)
# A self-contained development stack on a throwaway minikube cluster: aster
# (server, postgres, valkey) plus the compute backends (Trino, Trino Gateway,
# Spark Connect with YuniKorn and the Spark operator). It pulls only public
# upstream images, so any host with a container driver (podman or docker) can run
# it; nothing here needs a platform host or a private registry.

# Point kubectl at the local stack.
use-minikube:
    kubectl config use-context {{quote(kube_context)}}

# Refuse unintended ambient state; client commands also bind this context explicitly.
[private]
require-minikube:
    #!/usr/bin/env bash
    set -euo pipefail
    expected={{quote(kube_context)}}
    ctx=$(kubectl config current-context)
    if [ -z "$expected" ] || [ "$ctx" != "$expected" ]; then
        echo "ERROR: kubectl context is '$ctx', expected nonempty '$expected'." >&2
        echo "Run 'just use-minikube' to switch." >&2
        exit 1
    fi

# Start the minikube cluster (podman driver, containerd runtime) and open pod
# egress to the host network so image pulls and the Spark operator work.
minikube-start profile="local":
    #!/usr/bin/env bash
    set -euo pipefail
    if [ "{{container_engine}}" = "podman" ]; then
        # Rootless podman needs the explicit opt-in for both status and start;
        # minikube otherwise assumes the socket belongs to root.
        if MINIKUBE_ROOTLESS=true minikube status --profile={{minikube_profile}} >/dev/null 2>&1; then
            echo "minikube profile '{{minikube_profile}}' already running"
        else
            if [ {{quote(profile)}} = sim ] && [ -z "${CONTAINERS_CONF_OVERRIDE:-}" ]; then
                # Scope the StarRocks thread budget to creation of the simulation node.
                export CONTAINERS_CONF_OVERRIDE={{quote(sim_example)}}/containers.conf
            fi
            MINIKUBE_ROOTLESS=true minikube start \
                --profile={{minikube_profile}} \
                --driver=podman \
                --cpus={{stack_cpus}} \
                --memory={{stack_memory}} \
                --container-runtime=containerd
        fi
    elif minikube status --profile={{minikube_profile}} >/dev/null 2>&1; then
        echo "minikube profile '{{minikube_profile}}' already running"
    else
        minikube start \
            --profile={{minikube_profile}} \
            --driver=docker \
            --cpus={{stack_cpus}} \
            --memory={{stack_memory}} \
            --container-runtime=containerd
    fi
    just use-minikube
    just setup-network

# Rootless podman uses netavark + pasta with --no-map-gw, so bridge containers
# cannot route outbound. Add ip_forward + MASQUERADE inside the rootless netns
# (where the podman1 bridge lives), owned by aardvark-dns. Idempotent.
setup-network:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ "{{container_engine}}" != "podman" ]; then
        echo "setup-network: docker driver — no host NAT configuration needed."
        exit 0
    fi
    aardvark=$(pgrep -f aardvark-dns | head -1)
    if [ -z "$aardvark" ]; then
        echo "ERROR: aardvark-dns not found. Is minikube running?" >&2
        exit 1
    fi
    sudo nsenter -t "$aardvark" -n sysctl -w net.ipv4.ip_forward=1 >/dev/null
    if ! sudo nsenter -t "$aardvark" -n iptables -t nat -C POSTROUTING -s 192.168.49.0/24 -j MASQUERADE 2>/dev/null; then
        sudo nsenter -t "$aardvark" -n iptables -t nat -A POSTROUTING -s 192.168.49.0/24 -j MASQUERADE
    fi
    echo "setup-network: pod egress via podman1 ready"

minikube-stop:
    minikube stop --profile={{minikube_profile}}

# Delete the cluster and every volume it owns — the stack is disposable. The
# podman sweep is idempotent and clears the container/volume a failed start can
# leave behind, which minikube's own delete then cannot find.
minikube-delete:
    #!/usr/bin/env bash
    set -euo pipefail
    minikube delete --profile={{minikube_profile}} || true
    if [ "{{container_engine}}" = "podman" ]; then
        "{{container_engine}}" rm -f {{minikube_profile}} >/dev/null 2>&1 || true
        "{{container_engine}}" volume rm -f {{minikube_profile}} >/dev/null 2>&1 || true
    fi
    echo "deleted minikube profile '{{minikube_profile}}'"

# Build the server image and side-load it into minikube's containerd.
build-minikube: require-minikube
    #!/usr/bin/env bash
    set -euo pipefail
    image=aster-server:local
    "{{container_engine}}" build -t "$image" -f docker/Dockerfile.server .
    "{{container_engine}}" save "$image" \
        | "{{container_engine}}" exec -i {{minikube_profile}} \
            sh -c '
              set -e
              ctr -n k8s.io images import -
              # kubelet resolves an unqualified manifest name to
              # docker.io/library/aster-server:local, but the imported archive is
              # tagged localhost/aster-server:local by podman (or aster-server:local
              # by docker). Add the alias kubelet actually looks for.
              for src in localhost/aster-server:local aster-server:local; do
                  if ctr -n k8s.io images ls -q | grep -qx "$src"; then
                      ctr -n k8s.io images tag --force "$src" docker.io/library/aster-server:local
                      break
                  fi
              done
            '
    echo "loaded $image into minikube"

# Deploy or update a profile of the stack: local (default) | trino | spark | apps | sim.
stack-up profile="local": require-minikube
    #!/usr/bin/env bash
    set -euo pipefail
    if [ {{quote(profile)}} = "sim" ]; then
        (cd {{quote(sim_example)}} && devspace deploy --kube-context {{quote(kube_context)}})
    else
        devspace deploy --profile {{quote(profile)}} --kube-context {{quote(kube_context)}}
    fi

# Tear a profile down again.
stack-down profile="local": require-minikube
    #!/usr/bin/env bash
    set -euo pipefail
    if [ {{quote(profile)}} = "sim" ]; then
        (cd {{quote(sim_example)}} && devspace purge --kube-context {{quote(kube_context)}})
    else
        devspace purge --profile {{quote(profile)}} --kube-context {{quote(kube_context)}}
    fi

# One command from a bare host to a running stack: start minikube, build and
# side-load the server image, then deploy a profile.
stack-bootstrap profile="local": (minikube-start profile) build-minikube
    #!/usr/bin/env bash
    set -euo pipefail
    just stack-up {{quote(profile)}}
    if [ {{quote(profile)}} = "sim" ]; then
        just sim-status
    else
        just stack-status
    fi

# What is up, and is the compute path answering.
stack-status: require-minikube
    #!/usr/bin/env bash
    set -euo pipefail
    kubectl --context {{quote(kube_context)}} get pods -A -l app.kubernetes.io/part-of=aster
    kubectl --context {{quote(kube_context)}} get sparkconnect -n spark-jobs 2>/dev/null || true
    kubectl --context {{quote(kube_context)}} get svc -n trino 2>/dev/null || true

# Pods for the Authentik -> Aster -> StarRocks -> Polaris/RustFS example.
sim-status: require-minikube
    #!/usr/bin/env bash
    set -euo pipefail
    for namespace in authentik polaris trino starrocks aster; do
        echo "=== ${namespace} ==="
        kubectl --context {{quote(kube_context)}} -n "$namespace" get pods 2>/dev/null || true
    done

# Create the simulation's Authentik user, provider and client, then patch
# Alice's StarRocks grant into the Aster deployment and wait for its rollout.
sim-setup: require-minikube
    #!/usr/bin/env bash
    set -euo pipefail
    work=$(mktemp -d)
    forward_pid=""
    cleanup() {
        if [ -n "$forward_pid" ]; then
            kill "$forward_pid" 2>/dev/null || true
            wait "$forward_pid" 2>/dev/null || true
        fi
        rm -rf "$work"
    }
    trap cleanup EXIT
    kubectl --context {{quote(kube_context)}} -n authentik \
        port-forward --address 127.0.0.1 svc/authentik-server 19000:19000 \
        >"$work/authentik-forward.log" 2>&1 &
    forward_pid=$!
    ready=0
    for _ in $(seq 1 60); do
        if ! kill -0 "$forward_pid" 2>/dev/null; then
            cat "$work/authentik-forward.log" >&2
            echo "Authentik port-forward exited before becoming ready (is 127.0.0.1:19000 already in use?)" >&2
            exit 1
        fi
        if grep -q '^Forwarding from ' "$work/authentik-forward.log" \
            && curl -sf --max-time 3 http://127.0.0.1:19000/api/v3/root/config/ >/dev/null 2>&1; then
            ready=1
            break
        fi
        sleep 1
    done
    if [ "$ready" -ne 1 ]; then
        cat "$work/authentik-forward.log" >&2
        echo "timed out waiting for the Authentik port-forward (is 127.0.0.1:19000 already in use?)" >&2
        exit 1
    fi
    output=$(
        cd {{quote(root)}}
        AUTHENTIK_URL=http://127-0-0-1.sslip.io:19000 \
        AUTHENTIK_BOOTSTRAP_TOKEN=sim-authentik-bootstrap-token \
        ASTER_OIDC_CLIENT_SECRET=sim-aster-oidc-secret \
        python3 tests/authentik-sim-setup.py
    )
    printf '%s\n' "$output"
    alice_uuid=$(printf '%s\n' "$output" | sed -n 's/^AUTHENTIK_ALICE_UUID=//p')
    if [ -z "$alice_uuid" ]; then
        echo "authentik-sim-setup did not print AUTHENTIK_ALICE_UUID" >&2
        exit 1
    fi
    kubectl --context {{quote(kube_context)}} -n aster set env deployment/aster-server \
        ASTER_GRANTS="alice:starrocks,${alice_uuid}:starrocks"
    kubectl --context {{quote(kube_context)}} -n aster \
        rollout status deployment/aster-server --timeout=180s
    echo "sim setup complete; next run 'just sim-tunnel' and open http://127.0.0.1:8080"

# Forward the Aster UI and Authentik issuer to loopback for browser sign-in.
# Keep this running while using the browser or running `just sim-e2e`.
sim-tunnel: require-minikube
    #!/usr/bin/env bash
    set -euo pipefail
    pids=()
    cleanup() {
        for pid in ${pids[@]+"${pids[@]}"}; do
            kill "$pid" 2>/dev/null || true
            wait "$pid" 2>/dev/null || true
        done
    }
    trap cleanup EXIT INT TERM
    kubectl --context {{quote(kube_context)}} -n authentik \
        port-forward --address 127.0.0.1 svc/authentik-server 19000:19000 &
    pids+=("$!")
    kubectl --context {{quote(kube_context)}} -n aster \
        port-forward --address 127.0.0.1 svc/aster-server 8080:80 &
    pids+=("$!")
    echo "Aster UI: http://127.0.0.1:8080 ; Authentik issuer: http://127-0-0-1.sslip.io:19000"
    wait -n "${pids[@]}"

# Real Authentik browser login plus StarRocks -> Polaris query. Uses temporary
# recipe-owned loopback forwards and fails if either port is already in use.
sim-e2e suite="login": require-minikube
    #!/usr/bin/env bash
    set -euo pipefail
    work=$(mktemp -d)
    pids=()
    cleanup() {
        for pid in ${pids[@]+"${pids[@]}"}; do
            kill "$pid" 2>/dev/null || true
            wait "$pid" 2>/dev/null || true
        done
        rm -rf "$work"
    }
    trap cleanup EXIT INT TERM
    kubectl --context {{quote(kube_context)}} -n authentik \
        port-forward --address 127.0.0.1 svc/authentik-server 19000:19000 \
        >"$work/authentik-forward.log" 2>&1 &
    pids+=("$!")
    kubectl --context {{quote(kube_context)}} -n aster \
        port-forward --address 127.0.0.1 svc/aster-server 8080:80 \
        >"$work/aster-forward.log" 2>&1 &
    pids+=("$!")
    ready=0
    for _ in $(seq 1 60); do
        failed=0
        for pid in ${pids[@]+"${pids[@]}"}; do
            kill -0 "$pid" 2>/dev/null || failed=1
        done
        if [ "$failed" -ne 0 ]; then
            break
        fi
        if grep -q '^Forwarding from ' "$work/authentik-forward.log" \
            && grep -q '^Forwarding from ' "$work/aster-forward.log" \
            && curl -sf --max-time 2 http://127.0.0.1:19000/api/v3/root/config/ >/dev/null 2>&1 \
            && curl -sf --max-time 2 http://127.0.0.1:8080/login >/dev/null 2>&1; then
            ready=1
            break
        fi
        sleep 1
    done
    if [ "$ready" -ne 1 ]; then
        for log in "$work"/*.log; do
            if [ -f "$log" ]; then cat "$log" >&2; fi
        done
        echo "timed out waiting for recipe-owned loopback forwards on 127.0.0.1:8080 and :19000 (ports must be free)" >&2
        exit 1
    fi
    cd {{quote(root)}}
    export PLAYWRIGHT_CHROMIUM="${PLAYWRIGHT_CHROMIUM:-${ASTER_BROWSER_EXECUTABLE:-}}"
    case {{quote(suite)}} in
        login) python3 tests/aster-sim-login.py ;;
        starrocks) python3 tests/e2e/starrocks/probe.py {{quote(kube_context)}} ;;
        *) exit 2 ;;
    esac

# One command from a bare host with direnv/devenv active: start minikube, build
# and side-load the server image, deploy the example with native DevSpace
# commands (templated as `just stack-up sim`), initialize Authentik/grant and
# run the real browser gate.
getting-started:
    #!/usr/bin/env bash
    set -euo pipefail
    just stack-bootstrap sim
    just sim-setup
    just sim-e2e
    echo "Getting started complete. Stack is running; run 'just sim-tunnel' and open http://127.0.0.1:8080 (alice / sim-alice-password)."


# ------------------------------------------------------------- remote build host
# Optional: offload a build to another host over ssh (`ASTER_BUILD_HOST`). The
# local checkout stays the source of truth and `sync` mirrors it with --delete so
# stale files cannot survive. Build artefacts, devenv state and local run data
# are excluded, and both sides ignore them.

# Clear failure when the optional host is not configured.
require-build-host:
    @test -n "{{host}}" || { echo "ASTER_BUILD_HOST is unset: run 'just ci' locally, or set it to offload the build"; exit 1; }

sync: require-build-host
    rsync -a --delete --exclude target --exclude .devenv --exclude data {{root}}/ {{host}}:~/aster/

remote-check: sync
    ssh {{host}} 'cd ~/aster && {{remote}} cargo check --workspace --all-targets'

remote-test: sync
    ssh {{host}} 'cd ~/aster && {{remote}} just test'

remote-clippy: sync
    ssh {{host}} 'cd ~/aster && {{remote}} cargo clippy --workspace --all-targets -- -D warnings'

# Format on the build host and pull the result back, so the host owns the
# toolchain version that decides formatting.
fmt-remote: sync
    ssh {{host}} 'cd ~/aster && {{remote}} cargo fmt --all'
    rsync -a {{host}}:~/aster/crates/ {{root}}/crates/
    ssh {{host}} 'cd ~/aster && {{remote}} cargo fmt --all -- --check'

# Full gate on the build host.
remote-ci: sync
    ssh {{host}} 'cd ~/aster && {{remote}} just ci'
    @echo "REMOTE CI GREEN (fmt + clippy + tests + browser checks + features + repo + providers)"

# Exercise concurrent startup against disposable PostgreSQL.
metadata-bootstrap:
    cargo build --locked -p aster-server -p aster-controller
    bash tests/metadata-bootstrap.sh

# Real default/delegated conversation persistence against two disposable databases.
conversation-postgres:
    bash tests/conversation-postgres.sh

# Browser interaction against an isolated server and fake helper.
conversation-browser:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build -p aster-server
    export ASTER_SERVER_BIN="${ASTER_SERVER_BIN:-${CARGO_TARGET_DIR:-target}/debug/aster-server}"
    python3 tests/conversation-browser.py

# Legacy per-cell engines must survive an edit and autosave.
legacy-engine-browser:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build -p aster-server
    export ASTER_SERVER_BIN="${ASTER_SERVER_BIN:-${CARGO_TARGET_DIR:-target}/debug/aster-server}"
    python3 tests/legacy-engine-browser.py

# Measured cell conversation geometry with the real browser; no provider calls.
cell-panel-visual:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build -p aster-server
    export ASTER_SERVER_BIN="${ASTER_SERVER_BIN:-${CARGO_TARGET_DIR:-target}/debug/aster-server}"
    python3 tests/cell-panel-visual.py

# Team page actions with the real browser script and a disposable transport.
team-browser-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    python3 tests/team-browser.py
    echo 'team-browser-validation OK'

# Focused local Git transaction and notebook-format regressions.
notebook-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    report="$(mktemp)"
    trap 'rm -f "$report"' EXIT
    cargo test -p aster-server --lib gitstore::tests -- --list | grep -q '^gitstore::tests::.*: test$'
    cargo test -p aster-server --lib checkout_lock_ -- --list | grep -q '^gitstore::tests::checkout_lock_.*: test$'
    cargo test -p aster-core --lib notebook::tests -- --list | grep -q '^notebook::tests::.*: test$'
    cargo test -p aster-server --lib gitstore::tests
    cargo test -p aster-core --lib notebook::tests
    cargo test -p aster-core --test features 2>&1 | tee "$report"
    grep -Eq '[1-9][0-9]* scenarios \([1-9][0-9]* passed\)' "$report"
    grep -Fq 'Scenario: A SQL comment resembling a cell marker remains SQL' "$report"
    echo 'notebook-validation OK'

# Personal helper validation and subject-isolated fake-upstream routing.
ai-registration-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo test -p aster-server --lib ai::tests -- --list | grep -q '^ai::tests::.*: test$'
    cargo test -p aster-server --test ai_registration -- --list | grep -q ': test$'
    cargo test -p aster-core --lib llm::tests -- --list | grep -q '^llm::tests::.*: test$'
    cargo test -p aster-server --lib ai::tests
    cargo test -p aster-server --test ai_registration
    cargo test -p aster-core --lib llm::tests
    echo 'ai-registration-validation OK'

# Bound browse-catalog admission scenarios, including REST and Connect RPC.
catalog-routing-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    report="$(mktemp)"
    trap 'rm -f "$report"' EXIT
    cargo test -p aster-server --test contracts -- --tags @catalog-routing 2>&1 | tee "$report"
    grep -Eq '[1-9][0-9]* scenarios \([1-9][0-9]* passed\)' "$report"
    echo 'catalog-routing-validation OK'

# Protected bindings refuse shared-engine execution and privileged metadata.
odcs-context-boundary-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    [[ "$(hostname)" == build-host ]] || { echo 'S1 builds require Build-host' >&2; exit 1; }
    report="$(mktemp)"
    trap 'rm -f "$report"' EXIT
    cargo test -p aster-server --test ai_context_boundary -- --list >"$report"
    for name in denied_metadata_never_reaches_helper mixed_unbound_catalogs_are_never_retrieved workspace_index_uses_admitted_snapshot; do
      grep -Fx "$name: test" "$report"
    done
    cargo test -p aster-server --test ai_context_boundary 2>&1 | tee "$report"
    grep -Eq '^test result: ok\. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in [0-9.]+s$' "$report"
    cargo test -p aster-server --test contracts -- --tags @odcs-s1-bound 2>&1 | tee "$report"
    python3 tests/odcs-s1-report.py "$report"
    just backend-identity-validation
    just notebook-isolation-validation
    just ci
    just odcs-compose-smoke s1
    printf '%s\n' 'odcs-context-boundary-validation OK'

odcs-compose-smoke slice:
    #!/usr/bin/env bash
    set -euo pipefail
    [[ "$(hostname)" == build-host ]] || { echo 'S1 builds require Build-host' >&2; exit 1; }
    python3 tests/odcs-compose-smoke.py '{{slice}}'

# Approved narrow S4 original-source preview. No Cube/new-document acceptance.
odcs-original-preview-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    [[ "$(hostname)" == build-host ]] || exit 1
    rust="$(mktemp)"
    bdd="$(mktemp)"
    trap 'rm -f "$rust" "$bdd"' EXIT
    cargo test -p aster-server --test odcs_preview 2>&1 | tee "$rust"
    cargo test -p aster-server --test contracts -- --tags @odcs-s4-original-preview-bound 2>&1 | tee "$bdd"
    python3 tests/odcs-s4-original-preview-report.py "$rust" "$bdd"
    python3 tests/odcs-offline-validation.py odcs_preview full_document_preview_preserves_all_content
    just odcs-resolution-validation
    printf '%s\n' 'odcs-original-preview-validation OK (whole S4 pending Q4)'

odcs-resolution-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    [[ "$(hostname)" == build-host ]] || exit 1
    report="$(mktemp)"
    trap 'rm -f "$report"' EXIT
    cargo test -p aster-server --test odcs_resolution -- --list >"$report"
    for name in whole_contract_team_access_is_default_deny query_preparation_exposes_selected_meaning_and_binding_gaps qualified_collision_and_multiobject_resolution drift_and_provenance_do_not_replace_observation contract_reads_do_not_require_live_schema contract_reads_with_denied_observation_make_zero_catalog_calls contract_revocation_stops_next_request_disclosure; do grep -Fx "$name: test" "$report"; done
    cargo test -p aster-server --test odcs_resolution 2>&1 | tee "$report"
    grep -F 'test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;' "$report"
    cargo test -p aster-server --test contracts -- --tags @odcs-s3-bound 2>&1 | tee "$report"
    python3 tests/odcs-s3-report.py "$report"
    just catalog-routing-validation
    just odcs-document-validation
    just odcs-compose-smoke s3
    printf '%s\n' 'odcs-resolution-validation OK'

odcs-catalog-ui-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    [[ "$(hostname)" == build-host ]] || exit 1
    report=$(mktemp)
    trap 'rm -f "$report"' EXIT
    cargo test -p aster-server --test odcs_catalog_view 2>&1 | tee "$report"
    grep -Fq 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out' "$report"
    cargo test -p aster-server --test contracts -- --tags @odcs-s7-bound 2>&1 | tee "$report"
    python3 tests/odcs-s7-report.py "$report"
    just conversation-browser
    just odcs-resolution-validation
    just odcs-compose-smoke s7
    printf '%s\n' 'odcs-catalog-ui-validation OK'

odcs-document-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    [[ "$(hostname)" == build-host ]] || exit 1
    report="$(mktemp)"
    trap 'rm -f "$report"' EXIT
    cargo test -p aster-core --test odcs_documents -- --list >"$report"
    for name in multiobject_roundtrip_preserves_identity invalid_version_and_legacy_are_distinct; do grep -Fx "$name: test" "$report"; done
    cargo test -p aster-core --test odcs_documents 2>&1 | tee "$report"
    grep -F 'test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;' "$report"
    cargo test -p aster-server --test odcs_intake -- --list >"$report"
    for name in compiled_bundle_requires_no_author_tree compiled_bundle_selection_and_pins_are_explicit offline_schema_validation_is_distinct_from_support schema_valid_v31_is_rejected_without_conversion intake_preservation_does_not_expand_legacy_disclosure namespace_segments_survive_adapter_boundaries; do grep -Fx "$name: test" "$report"; done
    cargo test -p aster-server --test odcs_intake 2>&1 | tee "$report"
    grep -F 'test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;' "$report"
    cargo test -p aster-server --test contracts -- --tags @odcs-s2-bound 2>&1 | tee "$report"
    python3 tests/odcs-s2-report.py "$report"
    cargo test -p aster-server --test odcs_s2_rv -- --list >"$report"
    for name in browser_namespace_links_roundtrip semantic_segments_only_are_faithful_or_refused opaque_provider_namespaces_roundtrip oversized_manifest_is_refused_before_parsing nonregular_and_oversized_inputs_are_bounded; do grep -Fx "$name: test" "$report"; done
    cargo test -p aster-server --test odcs_s2_rv 2>&1 | tee "$report"
    grep -F 'test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;' "$report"
    python3 tests/odcs-offline-contract.py
    python3 tests/odcs-offline-validation.py
    just odcs-context-boundary-validation
    just polaris-generic-adapter-validation
    just odcs-compose-smoke s2
    printf '%s\n' 'odcs-document-validation OK'

backend-identity-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    report="$(mktemp)"
    trap 'rm -f "$report"' EXIT
    cargo test -p aster-server --test backend_identity -- --list >"$report"
    grep -q '^protected_binding_refuses_rest_connect_and_legacy_queries_before_engine_call: test$' "$report"
    grep -q '^missing_binding_cannot_browse_privileged_catalog_metadata: test$' "$report"
    cargo test -p aster-server --test backend_identity
    cargo test -p aster-core --lib config::tests
    cargo test -p aster-server --test polaris_generic_browse
    echo 'backend-identity-validation OK'

# Synthetic verified-session handoff; production Trino/Spark remain closed.
verified-engine-handoff-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    report="$(mktemp)"
    trap 'rm -f "$report"' EXIT
    cargo test -p aster-server --test backend_identity -- --list >"$report"
    grep -q '^protected_query_requires_a_live_session_before_authenticated_engine_handoff: test$' "$report"
    cargo test -p aster-core --lib state::tests::only_verified_identity_creation_marks_a_session_verified -- --list >"$report"
    grep -q '^state::tests::only_verified_identity_creation_marks_a_session_verified: test$' "$report"
    cargo test -p aster-engines --lib protected_trino_and_spark_refuse_without_backend_delegation -- --list >"$report"
    grep -q '^tests::protected_trino_and_spark_refuse_without_backend_delegation: test$' "$report"
    cargo test -p aster-server --test backend_identity
    cargo test -p aster-core --lib state::tests::only_verified_identity_creation_marks_a_session_verified -- --exact
    cargo test -p aster-engines --lib tests::protected_trino_and_spark_refuse_without_backend_delegation -- --exact
    just shared-group-validation
    echo 'verified-engine-handoff-validation OK'

# Notebook-scoped helper state through REST/Connect, Valkey and a real browser.
ai-selection-validation:
    bash tests/ai-selection.sh

# Verified OIDC group transport through sessions and exact grant matching.
shared-group-validation:
    bash tests/shared-group.sh

# Pinned Polaris Generic Table metadata, REST and Connect browse behavior.
polaris-generic-adapter-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo test -p aster-catalogs --test polaris_generic -- --list | grep -q ': test$'
    cargo test -p aster-server --test polaris_generic_browse -- --list | grep -q ': test$'
    cargo test -p aster-catalogs --test polaris_generic
    cargo test -p aster-server --test polaris_generic_browse
    echo 'polaris-generic-adapter-validation OK'

# Disposable Polaris 1.7 Generic Delta registration and real Spark row reads.
polaris-delta-validation:
    python3 tests/polaris-delta-live.py

# Disposable Trino 483 JWT/TLS, Iceberg, backend user policy and Aster route.
trino-data-policy-validation:
    python3 tests/trino-data-policy.py gate

# Disposable Authentik-issued token through the Trino passthrough adapter.
authentik-passthrough-validation:
    python3 tests/authentik-passthrough.py

# Disposable StarRocks all-in-one container and a real HTTP SQL query.
starrocks-live-validation:
    bash tests/starrocks-live.sh

# Actual Rust Spark Connect wire into a disposable authenticated fake proxy.
# This proves handoff only; protected production Spark remains disabled.
spark-proxy-handoff-validation:
    python3 tests/spark-proxy-wire.py gate

# Disposable Polaris Generic Delta rows with distinct RustFS IAM keys.
# Storage-policy proof only; protected Spark remains disabled.
spark-generic-storage-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    python3 tests/spark-generic-alice.py gate
    echo 'spark-generic-storage-validation OK'

# Legacy checkout ownership, content revision preconditions and API parity.
notebook-ownership-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    report="$(mktemp)"
    trap 'rm -f "$report"' EXIT
    cargo test -p aster-server --test notebook_ownership -- --list | grep -q ': test$'
    cargo test -p aster-server --test notebook_ownership
    just notebook-validation
    cargo test -p aster-server --test contracts -- --tags @notebook-ownership 2>&1 | tee "$report"
    grep -Eq '[1-9][0-9]* scenarios \([1-9][0-9]* passed\)' "$report"
    bash tests/notebook-ownership-postgres.sh
    echo 'notebook-ownership-validation OK'

# Disposable team workspaces; this is local branch isolation, not GitHub Sync.
notebook-isolation-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo test -p aster-server --test notebook_isolation -- --list | grep -q ': test$'
    cargo test -p aster-server --test notebook_isolation
    echo 'notebook-isolation-validation OK'

# Explicit Sync to a disposable bare repository; GitHub App proof is separate.
notebook-sync-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo test -p aster-server --test notebook_remote_sync -- --list | grep -q ': test$'
    selected="$(cargo test -p aster-server --lib -- --list)"
    for case in \
        remote_ref_advanced_during_sync_preserves_both_commits \
        remote_ref_created_during_sync_requires_a_new_observation \
        remote_ref_deleted_during_sync_is_not_recreated \
        pending_push_survives_lost_ack_and_ref_deletion \
        pending_push_reconciles_only_the_exact_bound_remote; do
        grep -Fxq "gitstore::tests::$case: test" <<<"$selected"
    done
    cargo test -p aster-server --lib one_repository_id_cannot_be_assigned_to_two_team_policies -- --list | grep -q ': test$'
    cargo test -p aster-server --test notebook_remote_sync
    cargo test -p aster-server --lib remote_ref_
    cargo test -p aster-server --lib pending_push_
    cargo test -p aster-server --lib one_repository_id_cannot_be_assigned_to_two_team_policies
    echo 'notebook-sync-validation OK'

# Durable team target and audit CAS in disposable PostgreSQL; no GitHub activation.
notebook-team-target-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    report="$(mktemp)"
    trap 'rm -f "$report"' EXIT
    bash tests/notebook-team-target-postgres.sh 2>&1 | tee "$report"
    grep -q '^notebook-team-target-postgres OK$' "$report"
    echo 'notebook-team-target-validation OK'

# Fake scoped GitHub App API plus disposable authenticated HTTPS Git transport.
github-app-adapter-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    selected="$(cargo test -p aster-server --test github_app -- --list)"
    for case in \
        installation_token_request_is_signed_and_scoped_to_one_repository \
        repository_identity_requires_exact_installation_and_numeric_id \
        repository_verification_never_follows_a_credentialed_redirect \
        explicit_pull_request_retry_reuses_exact_repository_head_and_base; do
        grep -Fxq "$case: test" <<<"$selected"
    done
    cargo test -p aster-server --lib credential_helper_refuses_a_different_origin -- --list | grep -q ': test$'
    cargo test -p aster-server --test github_app
    cargo test -p aster-server --lib credential_helper_refuses_a_different_origin
    python3 tests/notebook-git-https.py
    echo 'github-app-adapter-validation OK'

# Admin-only encrypted shared registrations; grants and use are a later gate.
shared-model-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo test -p aster-server --test shared_models -- --list | grep -q ': test$'
    cargo test -p aster-server --lib shared_models::tests -- --list | grep -q ': test$'
    cargo test -p aster-server --lib shared_models::tests
    cargo test -p aster-server --test shared_models
    bash tests/shared-model-postgres.sh
    bash tests/shared-model-chart.sh
    echo 'shared-model-validation OK'

# Fresh identity, scoped shared use, persisted choice and browser revocation.
shared-model-access-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo test -p aster-server --test shared_model_access -- --list | grep -q ': test$'
    cargo test -p aster-server --lib current_identity::tests -- --list | grep -q ': test$'
    cargo test -p aster-server --test shared_model_access
    cargo test -p aster-server --lib current_identity::tests
    just shared-model-validation
    just ai-selection-validation
    echo 'shared-model-access-validation OK'

# Real TLS Git clone, pinned ancestry, and credential isolation.
workspace-clone-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    python3 tests/notebook-git-https.py
    echo 'workspace-clone-validation OK'

# Durable workspace identities and owner-only access across login sessions.
workspace-identity-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    bash tests/workspace-postgres.sh
    echo 'workspace-identity-validation OK'

# Recover unpublished workspace files from real disposable S3 + PostgreSQL.
workspace-recovery-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    python3 tests/workspace-recovery.py

# Full browser/router flow plus real storage/Git service contracts in disposable fixtures.
workspace-e2e-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    ASTER_TEST_WORKSPACE_BROWSER=1 python3 tests/workspace-recovery.py
    echo 'workspace-e2e-validation OK'

workspace-browser-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    python3 tests/workspace-browser.py

# Open a seeded, disposable workspace in Chromium for manual validation (two-hour limit).
workspace-demo:
    #!/usr/bin/env bash
    set -euo pipefail
    ASTER_WORKSPACE_DEMO=1 ASTER_TEST_WORKSPACE_BROWSER=1 python3 tests/workspace-recovery.py

# Browser navigation, retry and stale-response checks against a controlled API.
catalog-navigation-browser:
    python3 tests/catalog-navigation-browser.py

# Build a named server/controller image without changing a running stack.
image-build image="aster-server:local":
    {{container_engine}} build -t {{quote(image)}} -f docker/Dockerfile.server .

# AI registry forms, ownership controls and credential handling in Chromium.
ai-registry-browser:
    python3 tests/ai-registry-browser.py

# Durable AI registries and encrypted personal credential migration in disposable PostgreSQL.
ai-registry-postgres-test:
    bash tests/personal-model-postgres.sh

# Real AI registry UI against a disposable PostgreSQL server, including restart.
ai-registry-live-browser:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build -p aster-server
    export ASTER_SERVER_BIN="${ASTER_SERVER_BIN:-${CARGO_TARGET_DIR:-target}/debug/aster-server}"
    python3 tests/ai-registry-live-browser.py

# AI registry domain/API regressions; browser and PostgreSQL gates are separate.
ai-registry-test:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo test -p aster-core --lib skills::tests
    cargo test -p aster-core --lib personal_model_grants
    cargo test -p aster-server --test ai_skills --test ai_registration --test conversations --test shared_model_access
    echo 'AI_REGISTRY_TEST_OK'

# Real notebook/cell UI with controlled model and MCP endpoints; no external actions.
notebook-ai-browser:
    cargo test -p aster-server --test ai_skills notebook_browser:: -- --nocapture

# Explicit local demo: registers a mock model/skill and runs synthetic SQL at localhost:8081.
mock-assistant-e2e:
    python3 tests/mock-assistant-test.py
    python3 tests/mock-assistant-e2e.py

# Requires the chart dependencies fetched by chart-lint.
managed-deployment-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build --locked --workspace --bin aster-server
    python3 tests/managed-deployment.py "${CARGO_TARGET_DIR:-target}/debug/aster-server"

# Managed access gates must fail if a named test disappears or is ignored.
access-admin-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    report=$(mktemp)
    trap 'rm -f "$report"' EXIT
    cargo test -p aster-server --lib access_tests:: | tee "$report"
    grep -Fq 'test result: ok. 3 passed; 0 failed; 0 ignored;' "$report"
    echo ACCESS_ADMIN_OK

access-compute-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    report=$(mktemp)
    trap 'rm -f "$report"' EXIT
    cargo test -p aster-server --test backend_identity managed_compute_obeys_exact_pairs_and_ignores_database_grants -- --exact | tee "$report"
    grep -Fq 'test result: ok. 1 passed; 0 failed; 0 ignored;' "$report"
    python3 tests/access-compute-browser.py
    echo ACCESS_COMPUTE_OK

access-ai-validation:
    #!/usr/bin/env bash
    set -euo pipefail
    report=$(mktemp)
    trap 'rm -f "$report"' EXIT
    cargo test -p aster-server --test conversations managed_ai_viewer_with_chat_grant -- --exact | tee "$report"
    grep -Fq 'test result: ok. 1 passed; 0 failed; 0 ignored;' "$report"
    echo ACCESS_AI_OK

result-views-browser:
    python3 tests/result-views-browser.py

sql-assistance-browser:
    python3 tests/sql-assistance-browser.py

mcp-test:
    python3 tests/inbound-mcp.py

[positional-arguments]
mcp *args:
    @python3 tools/aster_mcp.py "$@"

# Optional CPU-only inference in a separate disposable network, after getting-started.
sim-ai:
    #!/usr/bin/env bash
    set -euo pipefail
    engine={{quote(container_engine)}}
    "$engine" image inspect aster-server:local >/dev/null || {
        echo 'Run just getting-started first to build aster-server:local.' >&2
        exit 1
    }
    model=$("$engine" run -d --cpus=2 --memory=3g -e OLLAMA_HOST=127.0.0.1:7778 \
        -e OLLAMA_NUM_PARALLEL=1 docker.io/ollama/ollama@sha256:e9bc8a42cd42adeb2b53c7d8d0da89044b8f70e4a77980a6cf8093d0f61a96d0 serve)
    server=""
    cleanup() {
        if [ -n "$server" ]; then "$engine" rm -fv "$server" >/dev/null || echo "Server cleanup failed" >&2; fi
        "$engine" rm -fv "$model" >/dev/null
    }
    trap cleanup EXIT
    for _ in $(seq 1 30); do
        if "$engine" exec "$model" ollama list >/dev/null 2>&1; then break; fi
        sleep 1
    done
    "$engine" exec "$model" ollama pull qwen2.5-coder:0.5b
    # Keep dev identity on loopback. The engine is used only for SQL dialect guidance.
    server=$("$engine" run -d --network="container:$model" \
        -e ASTER_BIND=127.0.0.1:8080 -e ASTER_METRICS_BIND=127.0.0.1:9090 \
        -e ASTER_MOCK_ASSISTANT=1 -e ASTER_SIM_MODE=1 -e ASTER_ALLOW_PROTECTED_METADATA=1 \
        -e ASTER_NOTEBOOK_DIR=/data/notebooks -e ASTER_GRANTS=alice:starrocks \
        -e 'ASTER_ENGINES=starrocks;starrocks;https://127.0.0.1:8030' \
        -e 'ASTER_CATALOGS=polaris;mock;local' -e 'ASTER_CATALOG_BINDINGS=polaris;starrocks;polaris;protected' \
        aster-server:local)
    "$engine" run --rm -i --network="container:$model" \
        docker.io/library/python@sha256:8f4d8ec8d5b2dfa4e337d6d8daf296a1f71203635ba2a1986873e3f617ec8391 \
        python - <tests/sim-ai.py
