#!/usr/bin/env bash
# Binding for features/docker-image.feature: the server image build splits into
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

# `check` for a predicate that reads the logical instruction stream on stdin.
check_instructions() {
  local description="$1"
  shift
  if printf '%s\n' "$logic" | "$@" >/dev/null 2>&1; then
    echo "ok: ${description}"
  else
    echo "FAIL: ${description}" >&2
    failures=$((failures + 1))
  fi
}

not() { ! "$@"; }

logic=$(awk '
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

# One instruction that touches what it copied and then builds the workspace.
guard_is_live() {
  printf '%s\n' "$logic" | awk '
    /^RUN/ {
      touch_at = index($0, "find crates migrations -type f -exec touch {} +")
      build_at = index($0, "cargo build")
      workspace = index($0, "-p aster-server -p aster-controller")
      if (touch_at > 0 && build_at > 0 && workspace > 0 && touch_at < build_at) {
        found = 1
      }
    }
    END { exit found ? 0 : 1 }
  '
}

# A workspace build instruction exists before the crates are copied wholesale.
dependency_layer_first() {
  printf '%s\n' "$logic" | awk '
    /^COPY crates \.\/crates/ { copied = 1 }
    /^RUN/ && /cargo build/ && /-p aster-server -p aster-controller/ { if (!copied) found = 1 }
    END { exit found ? 0 : 1 }
  '
}

# The source-layer build runs after BOTH source copies. Tracking whichever copy
# came last in file order is not enough: with the crates copy moved below the
# build, the migrations copy alone would satisfy it, and the guarded build would
# then touch and rebuild the stubs.
source_layer_after_copies() {
  printf '%s\n' "$logic" | awk '
    /^COPY crates \.\/crates$/ { crates_copy = NR }
    /^COPY migrations \.\/migrations$/ { migrations_copy = NR }
    /^RUN/ && /cargo build/ && /-p aster-server -p aster-controller/ {
      if (crates_copy && migrations_copy && NR > crates_copy && NR > migrations_copy) found = 1
    }
    END { exit (crates_copy && migrations_copy && found) ? 0 : 1 }
  '
}

# --- the dependency layer ----------------------------------------------------
check_instructions "the build stage is declared" grep -qE '^FROM .* AS build$'

for member in core engines catalogs server controller tui; do
  check_instructions "the dependency layer takes crates/${member}'s manifest" \
    grep -qF "COPY crates/${member}/Cargo.toml ./crates/${member}/"
done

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

check_instructions "the dependency layer builds the server and the controller" \
  grep -qF 'cargo build --jobs 2 --release --locked -p aster-server -p aster-controller'
check_instructions "the dependency layer is built before the crates are copied" \
  dependency_layer_first

# --- the stub guard ----------------------------------------------------------
# The dependency layer compiles a stub for every member at image-build time, so
# cargo's fingerprints carry a build-time mtime while COPY brings the checkout's
# older ones in. Without a live touch in the same instruction as the build,
# cargo reuses the stubs.
check_instructions "the source layer touches what it copied, then builds it" \
  guard_is_live

check_instructions "the source layer copies the crates and the migrations" \
  awk '/^COPY crates \.\/crates$/ { crates = 1 } /^COPY migrations \.\/migrations$/ { migrations = 1 } END { exit (crates && migrations) ? 0 : 1 }'
check_instructions "the source-layer build runs after both copies" \
  source_layer_after_copies

# --- the layer is the cache --------------------------------------------------
check_instructions "the build declares no BuildKit cache mount" \
  not grep -q 'mount=type=cache'

check_instructions "the runtime stage copies the server binary" \
  grep -qF 'COPY --from=build /app/target/release/aster-server /usr/local/bin/aster-server'
check_instructions "the runtime stage copies the controller binary" \
  grep -qF 'COPY --from=build /app/target/release/aster-controller /usr/local/bin/aster-controller'

if [ "$failures" -ne 0 ]; then
  echo "docker-image FAILED (${failures} check(s))" >&2
  exit 1
fi
echo "docker-image OK"
