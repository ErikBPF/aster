#!/usr/bin/env bash
# Binding for docker/docker-image.feature: the server image build splits into
# a dependency layer keyed on the manifests and a source layer, and the guard
# that stops the source layer from being served by a stub survives.
#
# Wiring assertions on docker/Dockerfile.server. Proving the dependency layer is
# actually reused needs a container engine, so that evidence — a cold build, a
# source-only rebuild, and negative controls — is recorded with the change that
# introduced the split. This script needs no engine, so `just ci` can run it.
#
# Every assertion reads *logical instructions*, not raw lines: full-line comments
# are dropped, line continuations are joined into the single instruction Docker
# receives, and trailing comments are removed. A check that greps raw text can be
# satisfied by a commented-out guard followed by a live build, which is exactly
# the state that ships a stub.
set -euo pipefail

cd "$(dirname "$0")/.."

dockerfile=docker/Dockerfile.server
failures=0

report_case() {
  if (( failures == previous )); then
    echo "TOOLING_PASS $1"
  fi
  previous=$failures
}
previous=0

check_instructions() {
  local description="$1"
  shift
  if "$@" <<< "$logic" >/dev/null 2>&1; then
    echo "ok: ${description}"
  else
    echo "FAIL: ${description}" >&2
    failures=$((failures + 1))
  fi
}

not() { ! "$@"; }

instructions=$(awk '
  /^[[:space:]]*#/ { next }
  {
    line = $0
    sub(/[[:space:]]+#.*/, "", line)
    if (line ~ /\\[[:space:]]*$/) {
      sub(/\\[[:space:]]*$/, "", line)
      printf "%s ", line
      next
    }
    printf "%s\n", line
  }
' "$dockerfile")

# ONE instruction that follows both source copies, touches what it copied, and
# then builds the workspace. The three properties have to hold together: checked
# separately, an early guarded build of the stubs passes the guard check and a
# later unguarded build passes the ordering check, and the image ships stubs.
guarded_source_build() {
  awk '
    /^COPY crates \.\/crates$/ { crates_copy = NR }
    /^COPY migrations \.\/migrations$/ { migrations_copy = NR }
    /^RUN/ {
      touch_at = index($0, "find crates migrations -type f -exec touch {} +")
      build_at = index($0, "cargo build")
      workspace = index($0, "-p aster-server -p aster-controller")
      after_both = crates_copy && migrations_copy && NR > crates_copy && NR > migrations_copy
      if (after_both && touch_at > 0 && build_at > 0 && workspace > 0 && touch_at < build_at) {
        found = 1
      }
    }
    END { exit (crates_copy && migrations_copy && found) ? 0 : 1 }
  '
}

# Only the build stage before its first compilation can supply dependency inputs.
build=$(awk '/^FROM / { active = / AS build$/ } active' <<< "$instructions")
logic=$(awk '
  /^COPY crates \.\/crates$/ { exit }
  { print }
  /^RUN / && /cargo build/ { exit }
' <<< "$build")
check_instructions "the build stage is declared" grep -qE '^FROM .* AS build$'
check_instructions "the dependency layer takes the workspace manifest and lockfile" \
  grep -qxF 'COPY Cargo.toml Cargo.lock ./'

members=$(python3 -c '
import tomllib
with open("Cargo.toml", "rb") as manifest:
    print(*tomllib.load(manifest)["workspace"]["members"], sep="\n")
')
while IFS= read -r member; do
  check_instructions "the dependency layer takes ${member}'s manifest" \
    grep -qxF "COPY ${member}/Cargo.toml ./${member}/"
done <<< "$members"

# Every member needs a target file before cargo will resolve the workspace, and
# the two crates that declare a [[test]] need theirs. The stubs are written by a
# loop per target kind, so the check is that the loop covers every member.
check_instructions "the dependency layer stubs every library member" \
  grep -qF 'for crate in core engines catalogs server; do'
check_instructions "the dependency layer stubs every binary member" \
  grep -qF 'for crate in server controller tui; do'
check_instructions "the stub loops write the lib target" \
  grep -qF 'crates/${crate}/src/lib.rs'
check_instructions "the stub loops write the main target" \
  grep -qF 'crates/${crate}/src/main.rs'
check_instructions "the dependency layer writes both declared test targets" \
  awk '/crates\/core\/tests\/features\.rs/ && /crates\/server\/tests\/contracts\.rs/ { found = 1 } END { exit found ? 0 : 1 }'

check_instructions "the dependency layer builds both binaries before copying the crates" \
  grep -qE '^RUN .*cargo build --jobs 2 --release --locked -p aster-server -p aster-controller$'
report_case docker_dependency_layer

logic=$build
# --- the stub guard ----------------------------------------------------------
# The dependency layer compiles a stub for every member at image-build time, so
# cargo's fingerprints carry a build-time mtime while COPY brings the checkout's
# older ones in. Without a live touch in the same instruction as the build,
# cargo reuses the stubs.
check_instructions "the source layer copies the crates and the migrations" \
  awk '/^COPY crates \.\/crates$/ { crates = 1 } /^COPY migrations \.\/migrations$/ { migrations = 1 } END { exit (crates && migrations) ? 0 : 1 }'

# The one instruction that follows both copies, touches, and then builds.
check_instructions "the source-layer build touches what it copied, after both copies" \
  guarded_source_build

report_case docker_source_guard

logic=$instructions
# --- the layer is the cache --------------------------------------------------
check_instructions "the build declares no BuildKit cache mount" \
  not grep -qE -- '--mount=([^[:space:]]*,)?type=cache([,[:space:]]|$)'

# A COPY into an intermediate image cannot supply the final runtime.
logic=$(awk '
  /^FROM / { runtime = / AS runtime$/; stage = "" }
  runtime { stage = stage $0 ORS }
  END { printf "%s", stage }
' <<< "$instructions")
check_instructions "the runtime stage copies the server binary" \
  grep -qxF 'COPY --from=build /app/target/release/aster-server /usr/local/bin/aster-server'
check_instructions "the runtime stage copies the controller binary" \
  grep -qxF 'COPY --from=build /app/target/release/aster-controller /usr/local/bin/aster-controller'

report_case docker_runtime_layer

if [ "$failures" -ne 0 ]; then
  echo "docker-image FAILED (${failures} check(s))" >&2
  exit 1
fi
echo "docker-image OK"
