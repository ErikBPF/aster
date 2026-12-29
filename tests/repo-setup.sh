#!/usr/bin/env bash
# Binding for repo-setup.feature.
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

checkpoint() {
  if (( failures == 0 )); then
    echo "TOOLING_PASS $1"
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
check "rust-toolchain.toml pins a channel" contains rust-toolchain.toml '^channel = "[0-9]+[.][0-9]+[.][0-9]+"$'
checkpoint declared_toolchain

# --- one gate ----------------------------------------------------------------
for recipe in format-check lint test team-browser-validation ai-registry-browser managed-deployment-validation bdd-tooling; do
  check "the local gate runs $recipe" contains justfile "^ci: ([a-z-]+ )*$recipe( |$)"
done
tooling_gate() {
  just --show bdd-tooling | grep -E "^[[:space:]]*just ([a-z0-9-]+ )*$1( |$)"
}
for recipe in repo-check e2e-check local-stack-context-check getting-started-check chart-lint docker-image-check; do
  check "the tooling gate runs $recipe" tooling_gate "$recipe"
done
check "the repository contract includes feature discovery" contains justfile '^repo-check: features'
check "devenv enterTest runs the same gate" awk '
  /^  enterTest =/ {entry=1; next}
  entry && /^    just ci$/ {found=1}
  END {exit !found}
' devenv.nix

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
    grep -Fq "bash tests/check-bdd.sh cargo test --workspace" .github/workflows/test.yml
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

for browser in team-browser ai-registry-browser; do
  check "CI runs the $browser handoff" step_contains "Browser checks" "python3 tests/$browser.py"
done
check "CI runs the deployment check with Terraform" \
  step_contains "Managed deployment" "TERRAFORM_BIN=terraform python3 tests/managed-deployment.py"

check "the test workflow restores the compiled target" \
  step_contains "Restore target cache" "path: target/debug"
check "the test workflow saves the compiled target" \
  step_contains "Save target cache" "path: target/debug"
# The condition must be the whole conjunction: a substring test lets a rewritten
# `&&`/`||` keep the clause while making a cache miss sufficient on a pull
# request, which is the thrash the condition exists to prevent.
check "the compiled target is saved by the default branch only" \
  save_requires_default_branch

# The `key:` of a named cache step, whitespace-normalised so the restore and the
# save can be compared as expressions.
cache_step_key() {
  awk -v want="$1" '
    $0 ~ "^      - name: " want "$" { inside = 1; next }
    inside && /^      - name:/ { exit }
    inside && /^ *key:/ {
      line = $0
      sub(/^ *key: */, "", line)
      gsub(/[[:space:]]+/, " ", line)
      sub(/ $/, "", line)
      print
      exit
    }
  ' .github/workflows/test.yml
}

# The target cache key must be one expression across the restore and the save,
# must not follow the lockfile, and must follow the toolchain. The lockfile is the
# trap: a release bumps the workspace version there, and a key that followed it
# wrote a second multi-gigabyte entry per release until two entries exceeded the
# repository's whole cache budget. The toolchain does change the compiled output,
# so it stays in the key.
target_cache_keys_match() {
  local restore save
  restore=$(cache_step_key "Restore target cache")
  save=$(cache_step_key "Save target cache")
  [ -n "$restore" ] && [ "$restore" = "$save" ]
}
target_cache_key_ignores_the_lockfile() {
  case "$(cache_step_key "Save target cache")" in
    "" | *Cargo.lock*) return 1 ;;
    *) return 0 ;;
  esac
}
target_cache_key_follows_the_toolchain() {
  case "$(cache_step_key "Save target cache")" in
    *rust-toolchain.toml*) return 0 ;;
    *) return 1 ;;
  esac
}

check "the target cache restore and save carry the same key" target_cache_keys_match
check "the target cache key is stable across lockfile-only changes" target_cache_key_ignores_the_lockfile
check "the target cache key follows the toolchain" target_cache_key_follows_the_toolchain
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

check "the workflow installs protobuf includes" step_contains "Install protoc" "libprotobuf-dev"
check "the workflow groups concurrent builds by ref" contains .github/workflows/test.yml 'group: .*github[.]ref'
check "cargo cache restore precedes the gate and save follows it" awk '
  /- name: Restore cargo cache$/ {restore=NR}
  /- name: Format$/ {start=NR}
  /- name: Managed deployment$/ {finish=NR}
  /- name: Save cargo cache$/ {save=NR}
  END {exit !(restore && restore < start && start < finish && finish < save)}
' .github/workflows/test.yml
checkpoint workflow_triggers

# --- contracts sit next to their code ---------------------------------------
check "the features recipe covers root, legacy and colocated contracts" \
  bash -c '
    set -euo pipefail
    grep -Fq "[repo-setup.feature](../repo-setup.feature)" docs/behavior-index.md
    grep -Fq ".feature](../docker/" docs/behavior-index.md
    count=$(grep -Fc ".feature](" docs/behavior-index.md)
    just features | grep -Fx "features OK: $count file(s)"
  '

check "the inventory exercises duplicate titles within a feature" contains crates/server/tests/behavior_map.rs 'fn duplicate_scenario_titles[(][)]'
checkpoint contract_discovery

# Use a fixed miniature index so the two runners always have distinct totals.
check_bdd_reports() (
  local wrapper="$PWD/tests/check-bdd.sh" tooling="$PWD/tests/check-tooling.sh" fixture
  fixture=$(mktemp -d) || exit 1
  trap 'rm -rf "$fixture"' EXIT
  cd "$fixture" && mkdir docs || exit 1
  printf '%s\n' '| x | module | core | a | 1 |' '| x | journey | server | b | 2 |' >docs/behavior-index.md
  report() { bash "$wrapper" printf '%s\n' "$@"; }
  local core='1 scenario (1 passed)' server='2 scenarios (2 passed)'
  report 'BDD_RUNNER core' "$core" 'BDD_RUNNER server' "$server" || exit 1
  if report 'BDD_RUNNER core' "$server" 'BDD_RUNNER server' "$core"; then exit 1; fi
  if report 'BDD_RUNNER core' "$core" 'BDD_RUNNER server' '2 scenarios (1 passed, 1 skipped)'; then exit 1; fi
  if report 'BDD_RUNNER core' "$core" 'BDD_RUNNER server' '0 scenarios'; then exit 1; fi
  if report 'BDD_RUNNER core' "$core"; then exit 1; fi
  echo '- Rust test `example`' >>docs/behavior-index.md
  local all=('BDD_RUNNER core' "$core" 'BDD_RUNNER server' "$server")
  if report "${all[@]}"; then exit 1; fi
  report "${all[@]}" 'test example ... ok' || exit 1
  if report "${all[@]}" 'test example ... ok' 'test example ... ok'; then exit 1; fi
  if report "${all[@]}" 'test example ... ignored'; then exit 1; fi

  echo '- Repository test `demo` for sample.feature' >docs/behavior-index.md
  tooling_report() {
    printf '%s\n' "$@" >report && bash "$tooling" report
  }
  tooling_report 'TOOLING_PASS demo' || exit 1
  : >report || exit 1
  if bash "$tooling" report; then exit 1; fi
  if tooling_report 'TOOLING_PASS: demo'; then exit 1; fi
  if tooling_report 'TOOLING_PASS other'; then exit 1; fi
  if tooling_report 'TOOLING_PASS demo' 'TOOLING_PASS demo'; then exit 1; fi
  if tooling_report 'TOOLING_PASS demo' 'TOOLING_PASS extra'; then exit 1; fi
)
check "BDD summaries reject swapped, skipped, empty, missing, duplicate and extra results" check_bdd_reports

checkpoint local_ci_gate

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
chart_validation() {
  local recipe
  recipe=$(just --show chart-lint) &&
    grep -Fq 'helm template aster "$chart" | kubeconform' <<<"$recipe" &&
    grep -Fq 'kubeconform -strict -summary' <<<"$recipe"
}
check "the justfile renders and validates the default chart" chart_validation
check "the chart exposes a configurable image repository" \
  contains charts/aster/values.schema.json '"repository"'
check "the chart names no private registry" \
  bash -c '! grep -qiE "harbor" charts/aster/values.yaml charts/aster/values.schema.json charts/aster/templates/*.yaml'
check "the values schema accepts an immutable digest" \
  contains charts/aster/values.schema.json 'sha256:\[0-9a-f\]\{64\}'
# bdd-tooling also requires chart-lint to render and validate successfully.
checkpoint chart_rendering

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
    grep -Fq "platform: linux/amd64" .github/workflows/release.yml
    grep -Fq "platform: linux/arm64" .github/workflows/release.yml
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

checkpoint release_defaults

# --- secrets -----------------------------------------------------------------
no_tracked_secrets() {
  local tracked
  tracked=$(git ls-files -- '*.secrets.json' '.env' '*/.env') && [[ -z "$tracked" ]]
}
check "no tracked *.secrets.json or .env" no_tracked_secrets
for key in database_url state_url oidc_client_secret; do
  check "the server reads $key from a Secret" bash -c '
    grep -A2 "secretKeyRef:" charts/aster/templates/server-deployment.yaml | grep -Eq "key: $1$"
  ' _ "$key"
done
check "values.yaml carries no credential keys" \
  bash -c '! sed "s/#.*//" charts/aster/values.yaml | grep -Eq "client_secret|api_key|password"'
check ".gitignore covers local secrets" bash -c 'grep -q "\*.secrets.json" .gitignore && grep -q "^\.env$" .gitignore'

checkpoint secret_sources

if [ "$failures" -ne 0 ]; then
  echo "repo-setup FAILED (${failures} check(s))" >&2
  exit 1
fi
echo "repo-setup OK"
