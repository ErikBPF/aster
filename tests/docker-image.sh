#!/usr/bin/env bash
# Binding for features/docker-image.feature: the server image build splits into
# a dependency layer keyed on the manifests and a source layer, and the guard
# that stops the source layer from being served by a stub survives.
#
# Wiring assertions on docker/Dockerfile.server. Proving the dependency layer is
# actually reused needs a container engine, so that evidence — a cold build, a
# source-only rebuild, and a negative control with the guard removed — is
# recorded with the change that introduced the split. This script needs no
# engine, so `just ci` can run it.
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

# First line number carrying a fixed string.
line_of() {
  grep -nF "$1" "$dockerfile" | head -1 | cut -d: -f1
}

# --- the dependency layer ----------------------------------------------------
check "the build stage is declared" grep -qE '^FROM .* AS build$' "$dockerfile"

for member in core engines catalogs server controller tui; do
  check "the dependency layer takes crates/${member}'s manifest" \
    grep -qF "COPY crates/${member}/Cargo.toml ./crates/${member}/" "$dockerfile"
done

# Every member needs a target file before cargo will resolve the workspace, and
# the two crates that declare a [[test]] need theirs. The stubs are written by a
# loop per target kind, so the check is that the loop covers every member.
check "the dependency layer stubs every library member" \
  grep -qF 'for crate in core engines catalogs server; do' "$dockerfile"
check "the dependency layer stubs every binary member" \
  grep -qF 'for crate in server controller tui; do' "$dockerfile"
check "the stub loops write the lib target" \
  grep -qF 'crates/${crate}/src/lib.rs' "$dockerfile"
check "the stub loops write the main target" \
  grep -qF 'crates/${crate}/src/main.rs' "$dockerfile"
check "the dependency layer writes both declared test targets" \
  bash -c "grep -qF 'crates/core/tests/features.rs' '$dockerfile' && grep -qF 'crates/server/tests/contracts.rs' '$dockerfile'"

check "the dependency layer builds the server and the controller" \
  grep -qF 'cargo build --jobs 2 --release --locked -p aster-server -p aster-controller' "$dockerfile"

dependency_build=$(line_of 'cargo build --jobs 2 --release --locked -p aster-server -p aster-controller') || true
copied_crates=$(line_of 'COPY crates ./crates') || true
check "the dependency layer is built before the crates are copied" \
  bash -c "test -n '${dependency_build:-}' && test -n '${copied_crates:-}' && test '${dependency_build:-0}' -lt '${copied_crates:-0}'"

# --- the stub guard ----------------------------------------------------------
# The dependency layer compiles a stub for every member at image-build time, so
# cargo's fingerprints carry a build-time mtime while COPY brings the checkout's
# older ones in. Without the touch cargo reuses the stubs.
check "the source layer touches what it copied" \
  grep -qF 'find crates migrations -type f -exec touch {} +' "$dockerfile"

touch_line=$(line_of 'find crates migrations -type f -exec touch {} +') || true
next_line=$(sed -n "$(( ${touch_line:-0} + 1 ))p" "$dockerfile" 2>/dev/null || true)
check "the touch is in the same build step as the build it protects" \
  bash -c "printf '%s' '${next_line:-}' | grep -q 'cargo build'"

check "the source layer copies the crates and the migrations" \
  bash -c "grep -qF 'COPY crates ./crates' '$dockerfile' && grep -qF 'COPY migrations ./migrations' '$dockerfile'"

# --- the layer is the cache --------------------------------------------------
# Strip comments first: the Dockerfile names the mount it deliberately avoids,
# and the check is about instructions, not prose.
check "the build declares no BuildKit cache mount" \
  bash -c "! sed 's/#.*//' '$dockerfile' | grep -q 'mount=type=cache'"

check "the runtime stage copies the server binary" \
  grep -qF 'COPY --from=build /app/target/release/aster-server /usr/local/bin/aster-server' "$dockerfile"
check "the runtime stage copies the controller binary" \
  grep -qF 'COPY --from=build /app/target/release/aster-controller /usr/local/bin/aster-controller' "$dockerfile"

if [ "$failures" -ne 0 ]; then
  echo "docker-image FAILED (${failures} check(s))" >&2
  exit 1
fi
echo "docker-image OK"
