#!/usr/bin/env bash
# Binding for charts/aster/protected-catalog-chart.feature: renders the chart and
# asserts a protected catalog reaches ASTER_CATALOGS with no server credential.
# No cluster is needed.
set -euo pipefail
cd "$(dirname "$0")/.."

rendered=$(mktemp)
trap 'rm -f "$rendered"' EXIT

value_of() {
  # The value line that follows the named env var.
  grep -A1 "name: $1$" "$rendered" | sed -n '2p'
}

# Default: the catalog authenticates (or browses anonymously) with no marker.
helm template aster charts/aster --show-only templates/server-deployment.yaml >"$rendered"
value_of ASTER_CATALOGS | grep -q 'polaris;polaris;http://polaris:8181;quickstart_catalog$' \
  || { echo 'default chart did not render the unprotected catalog' >&2; exit 1; }
if value_of ASTER_CATALOGS | grep -q 'protected'; then
  echo 'default chart unexpectedly marked the catalog protected' >&2
  exit 1
fi

echo 'PASS catalog_default for The default chart leaves a catalog unprotected'

# A protected catalog renders the seventh field and leaves the two credential
# fields empty, so the server browses with the caller's token.
helm template aster charts/aster --show-only templates/server-deployment.yaml \
  --set 'catalogs[0].id=polaris,catalogs[0].kind=polaris,catalogs[0].endpoint=http://polaris:8181,catalogs[0].catalog=quickstart_catalog,catalogs[0].protected=true' \
  >"$rendered"
value_of ASTER_CATALOGS | grep -q 'polaris;polaris;http://polaris:8181;quickstart_catalog;;;protected$' \
  || { echo 'protected catalog did not render the protected field' >&2; exit 1; }

echo 'PASS catalog_no_credential for A protected catalog renders the protected field with no credential'

echo 'protected-catalog-chart OK'
