#!/usr/bin/env bash
# Binding for charts/aster/chart-sim-mode.feature: renders the chart and asserts what
# each simulation switch reaches. No cluster is needed.
set -euo pipefail
cd "$(dirname "$0")/.."

rendered=$(mktemp)
trap 'rm -f "$rendered"' EXIT

render() {
  helm template aster charts/aster "$@"
}

value_of() {
  # The value line that follows the named env var.
  grep -A1 "name: $1$" "$rendered" | sed -n '2p'
}

# Default: neither switch reaches the server.
render >"$rendered"
for name in ASTER_SIM_MODE ASTER_ALLOW_PROTECTED_METADATA; do
  if grep -q "name: $name$" "$rendered"; then
    echo "default chart unexpectedly sets $name" >&2
    exit 1
  fi
done

echo 'PASS simulation_default for The default chart runs neither simulation switch'

# Simulation mode alone.
render --set server.simMode=true >"$rendered"
grep -q 'name: ASTER_SIM_MODE$' "$rendered" || { echo 'simMode did not set ASTER_SIM_MODE' >&2; exit 1; }
value_of ASTER_SIM_MODE | grep -q 'value: "1"' || { echo 'ASTER_SIM_MODE is not 1' >&2; exit 1; }
if grep -q 'name: ASTER_ALLOW_PROTECTED_METADATA$' "$rendered"; then
  echo 'simMode alone set the metadata policy' >&2
  exit 1
fi

echo 'PASS simulation_only for Simulation mode alone reaches the server'

# Both switches.
render --set server.simMode=true --set server.allowProtectedMetadata=true >"$rendered"
for name in ASTER_SIM_MODE ASTER_ALLOW_PROTECTED_METADATA; do
  grep -q "name: $name\$" "$rendered" || { echo "both switches omitted $name" >&2; exit 1; }
  value_of "$name" | grep -q 'value: "1"' || { echo "$name is not 1" >&2; exit 1; }
done

echo 'PASS simulation_metadata for Both switches reach the server'

# The metadata policy without simulation mode must not render.
if render --set server.allowProtectedMetadata=true >"$rendered" 2>/dev/null; then
  echo 'chart accepted the metadata policy without simulation mode' >&2
  exit 1
fi

echo 'PASS metadata_requires_simulation for The metadata policy without simulation mode is refused at render time'

echo 'chart-sim-mode OK'
