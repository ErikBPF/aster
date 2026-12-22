#!/usr/bin/env bash
# Binding for features/repo-setup.feature.
#
# These are tooling assertions, so they are checked here instead of through a
# Gherkin runner: every check prints what it verified, and any failure exits
# non-zero so `just ci` stops.
set -euo pipefail

cd "$(dirname "$0")/.."

failures=0

check() {
  local description="$1"
  shift
  if "$@" >/dev/null 2>&1; then
    echo "ok: ${description}"
  else
    echo "FAIL: ${description}" >&2
    failures=$((failures + 1))
  fi
}

contains() {
  grep -Eq "$2" "$1"
}

# --- toolchain is declared ---------------------------------------------------
check "devenv.yaml requests the rolling devenv nixpkgs input" \
  contains devenv.yaml 'github:cachix/devenv-nixpkgs/rolling'
for tool in cargo rustc rustfmt clippy just; do
  check "devenv.nix provides ${tool}" contains devenv.nix "pkgs\\.${tool}"
done
check "devenv.nix provides helm" contains devenv.nix 'pkgs\.kubernetes-helm'
check "rust-toolchain.toml pins a channel" contains rust-toolchain.toml 'channel'

# --- one gate ----------------------------------------------------------------
check "justfile defines a ci gate" contains justfile '^ci:'
check "the ci gate includes the repository contract" contains justfile 'repo-check'
check "devenv enterTest runs just" contains devenv.nix 'just ci'

# --- the gate runs in CI -----------------------------------------------------
check "the test workflow exists" test -f .github/workflows/test.yml
check "the test workflow runs on push and on pull requests" \
  bash -c 'grep -Eq "^  push:" .github/workflows/test.yml && grep -Eq "^  pull_request:" .github/workflows/test.yml'
# An unfiltered pull request trigger: the scenario says every pull request, and
# a `paths` filter silently skips a PR that touches only the workflow, the
# contracts or the docs.
check "the test workflow runs on every pull request, not a path-filtered subset" \
  bash -c '! awk "/^on:/{f=1;next} f && /^[a-zA-Z]/{f=0} f" .github/workflows/test.yml | grep -Eq "^[[:space:]]+paths:"'

# One trigger's indented sub-lines from the `on:` block, so a filter is read from
# the trigger it belongs to rather than from the file.
trigger_body() {
  awk -v key="$1" '
    /^on:/ { inon = 1; next }
    inon && /^[^[:space:]]/ { inon = 0 }
    inon && $0 == "  " key ":" { inp = 1; next }
    inp && /^  [^[:space:]]/ { inp = 0 }
    inp { print }
  ' .github/workflows/test.yml
}

# `push:` restricted to the default branch. An unfiltered one fires this job a
# second time for every branch that has a pull request open: the push event
# carries `refs/heads/<branch>` and the pull request event `refs/pull/N/merge`,
# so the concurrency group cannot cancel one against the other. The branch push
# also cannot seed the target cache, which only the default branch does.
push_is_default_branch_only() {
  local body
  body=$(trigger_body push)
  printf '%s\n' "$body" | grep -Eq '^[[:space:]]+branches:[[:space:]]*\[main\][[:space:]]*$' &&
    ! printf '%s\n' "$body" | grep -Eq '\[[^]]*,'
}

# `pull_request:` with no `branches`/`paths`/`tags` filter, so every pull request
# is gated.
pull_request_has_no_filter() {
  local body
  body=$(trigger_body pull_request)
  ! printf '%s\n' "$body" | grep -Eq '(branches|paths|tags)(-ignore)?:'
}

check "the test workflow restricts pushes to the default branch" push_is_default_branch_only
check "the test workflow leaves the pull request trigger unfiltered" pull_request_has_no_filter
check "the test workflow runs the commands the gate runs" \
  bash -c '
    set -euo pipefail
    grep -Fq "cargo fmt --all -- --check" .github/workflows/test.yml
    grep -Fq "cargo clippy --workspace --all-targets -- -D warnings" .github/workflows/test.yml
    grep -Fq "cargo test --workspace" .github/workflows/test.yml
  '
check "the test workflow restores the cargo cache and saves it whatever the outcome" \
  bash -c '
    set -euo pipefail
    grep -Fq "actions/cache/restore@" .github/workflows/test.yml
    grep -Fq "actions/cache/save@" .github/workflows/test.yml
    grep -Eq "if: always\(\) && steps\.[a-z-]+\.outputs\.cache-hit != .true." .github/workflows/test.yml
  '
check "the test workflow cancels an in-flight run of the same ref" \
  contains .github/workflows/test.yml 'cancel-in-progress: true'
check "the test workflow installs the protoc the build scripts need" \
  contains .github/workflows/test.yml 'protobuf-compiler'
# The restore and the save are separate steps carrying the same path, so each is
# read from its own block: one file-wide grep would still pass with either step
# deleted, and the save step would cover for a missing restore.
step_contains() {
  awk -v want="$1" -v needle="$2" '
    $0 ~ "^      - name: " want "$" { inside = 1; next }
    inside && /^      - name:/ { exit }
    inside && index($0, needle) { found = 1 }
    END { exit found ? 0 : 1 }
  ' .github/workflows/test.yml
}

# The save condition must be the whole conjunction. A substring test is not
# enough: rewriting the final `&&` as `||` keeps the default-branch clause while
# making a cache miss sufficient on its own, so a pull request would write a
# multi-gigabyte branch-scoped entry and the shared cache would thrash. Whitespace
# is normalised, the expression is not.
save_requires_default_branch() {
  local actual expected
  actual=$(awk -v want="Save target cache" '
    $0 ~ "^      - name: " want "$" { inside = 1; next }
    inside && /^      - name:/ { exit }
    inside && /^ *if:/ {
      line = $0
      sub(/^ *if: */, "", line)
      gsub(/[[:space:]]+/, " ", line)
      sub(/ $/, "", line)
      print line
      exit
    }
  ' .github/workflows/test.yml)
  expected="always() && github.ref == 'refs/heads/main' && steps.target-cache.outputs.cache-hit != 'true'"
  [ "$actual" = "$expected" ]
}

check "the test workflow restores the compiled target" \
  step_contains "Restore target cache" "path: target/debug"
check "the test workflow saves the compiled target" \
  step_contains "Save target cache" "path: target/debug"
# The condition must be the whole conjunction: a substring test lets a rewritten
# `&&`/`||` keep the clause while making a cache miss sufficient on a pull
# request, which is the thrash the condition exists to prevent.
check "the compiled target is saved by the default branch only" \
  save_requires_default_branch
check "the test workflow installs the browser the S7 contract drives" \
  contains .github/workflows/test.yml 'playwright install'
check "every workflow action is pinned to a full commit SHA" \
  bash -c '
    set -euo pipefail
    while IFS= read -r line; do
      printf "%s" "$line" | grep -Eq "uses: *[^ ]+@[0-9a-f]{40}([[:space:]]|$)" || {
        echo "unpinned action: ${line}" >&2
        exit 1
      }
    done < <(grep -rh "uses:" .github/workflows/)
  '

# --- contracts sit next to their code ---------------------------------------
check "the features recipe covers root and crate contracts" \
  bash -c 'grep -q "features/\*.feature" justfile && grep -q "crates/\*/features/\*.feature" justfile'
for file in features/*.feature crates/*/features/*.feature; do
  check "${file} declares a Feature" contains "$file" '^Feature:'
  check "${file} declares at least one Scenario" contains "$file" 'Scenario'
done
for crate in core engines catalogs server controller tui; do
  check "crates/${crate}/features exists" test -d "crates/${crate}/features"
done

# --- local stack -------------------------------------------------------------
check "docker-compose.yml declares postgres, server and controller" \
  bash -c 'grep -q "^  postgres:" docker-compose.yml && grep -q "^  server:" docker-compose.yml && grep -q "^  controller:" docker-compose.yml'
compose_config() {
  if command -v podman >/dev/null 2>&1; then
    podman compose -f docker-compose.yml config "$@"
  else
    docker compose -f docker-compose.yml config "$@"
  fi
}
check "the compose file is valid for the container engine" \
  compose_config
compose_loopback() (
  unset ASTER_PORT ASTER_METRICS_PORT ASTER_DB_PORT ASTER_STATE_PORT ASTER_IDP_PORT
  compose_config --format json \
    | jq -e '[.services[].ports[]?] | length > 0 and all(.[]; .host_ip == "127.0.0.1")'
)
check "compose development ports bind to loopback" compose_loopback

# --- chart -------------------------------------------------------------------
for file in charts/aster/Chart.yaml charts/aster/values.yaml charts/aster/values.schema.json; do
  check "${file} exists" test -f "$file"
done
check "the chart ships a Secret template" test -f charts/aster/templates/secret.yaml
check "the justfile renders and validates the chart" contains justfile 'kubeconform'
check "the chart exposes a configurable image repository" \
  contains charts/aster/values.schema.json '"repository"'
check "the chart names no private registry" \
  bash -c '! grep -qiE "harbor" charts/aster/values.yaml charts/aster/values.schema.json charts/aster/templates/*.yaml'
check "the values schema accepts an immutable digest" \
  contains charts/aster/values.schema.json 'sha256:\[0-9a-f\]\{64\}'
check "the chart defaults to the Docker Hub image for its version" \
  bash -c '
    set -euo pipefail
    version=$(sed -n "s/^version:[[:space:]]*//p" charts/aster/Chart.yaml | tr -d "\"")
    grep -Eq "^[[:space:]]+repository: docker.io/erikbogado/aster$" charts/aster/values.yaml
    grep -Eq "^[[:space:]]+tag:[[:space:]]*\"?v${version}\"?$" charts/aster/values.yaml
  '
check "the local chart install overrides the published image and preserves existing values" \
  bash -c '
    set -euo pipefail
    grep -q "image.repository=aster-server" justfile
    grep -q "image.tag=local" justfile
    grep -q -- "--reset-then-reuse-values" justfile
  '
check "the release workflow publishes image and OCI chart on version tags" \
  bash -c '
    set -euo pipefail
    grep -Fq "v*" .github/workflows/release.yml
    grep -Fq "docker.io/erikbogado/aster" .github/workflows/release.yml
    grep -Fq "secrets.DOCKERHUB_USERNAME" .github/workflows/release.yml
    grep -Fq "secrets.DOCKERHUB_TOKEN" .github/workflows/release.yml
    grep -Fq "helm push dist/aster-*.tgz oci://ghcr.io/erikbpf/charts" .github/workflows/release.yml
    awk "/^  chart:/ { chart = 1 } chart && /^    needs: merge\$/ { found = 1 } END { exit !found }" .github/workflows/release.yml
    ! grep -Eq "uses:.*@(v|main|master)" .github/workflows/release.yml
  '
check "the release workflow publishes multi-architecture images on native runners" \
  bash -c '
    set -euo pipefail
    grep -Fq "runner: ubuntu-latest" .github/workflows/release.yml
    grep -Fq "runner: ubuntu-24.04-arm" .github/workflows/release.yml
    grep -Fq "matrix.platform" .github/workflows/release.yml
    grep -Fq "docker buildx imagetools create" .github/workflows/release.yml
    ! grep -Fq "setup-qemu-action" .github/workflows/release.yml
  '
check "the chart carries Artifact Hub metadata" \
  contains charts/aster/Chart.yaml 'artifacthub.io/category: data-processing'
check "the chart carries an Artifact Hub license" \
  contains charts/aster/Chart.yaml 'artifacthub.io/license: Apache-2.0'
check "the chart does not mark the release as Artifact Hub pre-release" \
  bash -c '! grep -Fq "artifacthub.io/prerelease: \"true\"" charts/aster/Chart.yaml'
check "the chart carries Artifact Hub links" \
  contains charts/aster/Chart.yaml 'artifacthub.io/links:'

# --- secrets -----------------------------------------------------------------
check "no tracked *.secrets.json" \
  bash -c '! git ls-files -z | tr "\0" "\n" | grep -q "\.secrets\.json$"'
check "no tracked .env file" bash -c '! git ls-files -z | tr "\0" "\n" | grep -qE "(^|/)\.env$"'
check "values.yaml carries no credential keys" \
  bash -c '! sed "s/#.*//" charts/aster/values.yaml | grep -Eq "client_secret|api_key|password"'
check ".gitignore covers local secrets" bash -c 'grep -q "\*.secrets.json" .gitignore && grep -q "^\.env$" .gitignore'

if [ "$failures" -ne 0 ]; then
  echo "repo-setup FAILED (${failures} check(s))" >&2
  exit 1
fi
echo "repo-setup OK"
