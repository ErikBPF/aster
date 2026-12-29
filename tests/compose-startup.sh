#!/usr/bin/env bash
# Run the public recipe in its own project. Never take over a developer's stack.
set -euo pipefail
cd "$(dirname "$0")/.."
export CONTAINER_ENGINE=podman
export COMPOSE_DISABLE_ENV_FILE=1
unset ASTER_PORT ASTER_METRICS_PORT ASTER_STATE_PORT ASTER_DB_PORT ASTER_IDP_PORT
unset POSTGRES_PASSWORD POSTGRES_USER POSTGRES_DB VALKEY_PASSWORD KC_ADMIN_USER KC_ADMIN_PASSWORD
unset ASTER_ENGINES ASTER_CATALOGS ASTER_CATALOG_BINDINGS ASTER_GRANTS ASTER_WORKSPACES_ENABLED OTEL_EXPORTER_OTLP_ENDPOINT
work=$(mktemp -d)
export COMPOSE_PROJECT_NAME="aster-check-${work##*.}"
COMPOSE_PROJECT_NAME=${COMPOSE_PROJECT_NAME,,}
export COMPOSE_FILE="$PWD/docker-compose.yml"
image="localhost/$COMPOSE_PROJECT_NAME:local"
started=false
cleanup() {
  local rc=$?
  if "$started"; then
    podman compose down -v || rc=1
    if podman image exists "$image"; then podman image rm "$image" >/dev/null || rc=1; fi
  fi
  rm -f "$work/override.yml" || rc=1
  rmdir "$work" || rc=1
  exit "$rc"
}
trap cleanup EXIT
podman compose config --format json | jq -e '
  .services as $s | ($s | has("postgres") and has("server") and has("controller"))
  and ([$s[].ports[]?] | length > 0 and all(.[]; .host_ip == "127.0.0.1"))'
cat >"$work/override.yml" <<YAML
services:
  server:
    image: $image
  controller:
    image: $image
YAML
export COMPOSE_FILE="$COMPOSE_FILE:$work/override.yml"
export ASTER_PORT=127.0.0.1:0 ASTER_METRICS_PORT=127.0.0.1:0 ASTER_IDP_PORT=127.0.0.1:0
export ASTER_DB_PORT=127.0.0.1:0 ASTER_STATE_PORT=127.0.0.1:0
started=true
just compose-up
address=$(podman compose port server 8080)
[[ "$address" =~ ^127\.0\.0\.1:[0-9]+$ ]]
[[ $(curl -fsS --retry 10 --retry-connrefused --max-time 5 "http://$address/healthz") == ok ]]
echo 'FIXTURE_PASS compose_startup'
