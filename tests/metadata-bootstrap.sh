#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
grep -Fxq '  Scenario: Both writers wait for the same schema transaction' crates/controller/src/metadata-bootstrap.feature
name="aster-bootstrap-$$-$RANDOM"
work=$(mktemp -d)
children=()
container=
cleanup() {
  for pid in "${children[@]}"; do
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
  done
  if [[ -n "$container" ]]; then podman rm -fv "$container" >/dev/null 2>&1 || true; fi
  rm -rf "$work"
}
trap cleanup EXIT
container=$(podman run -d --name "$name" -e POSTGRES_PASSWORD=disposable-test \
  -p 127.0.0.1::5432 docker.io/library/postgres:17-alpine)
sql() { podman exec "$name" psql -XAtq -v ON_ERROR_STOP=1 -U postgres -c "$1"; }
for _ in {1..60}; do
  if podman exec "$name" pg_isready -h 127.0.0.1 -U postgres >/dev/null 2>&1; then break; fi
  sleep 1
done
port=$(podman port "$name" 5432/tcp | cut -d: -f2)
# Hold the deployed ASTERMET key so the test does not depend on startup timing.
sql 'SELECT pg_advisory_lock(0x41535445524d4554); SELECT pg_sleep(90)' >/dev/null 2>&1 &
holder=$!
for _ in {1..30}; do
  owner=$(sql "SELECT pid FROM pg_locks WHERE locktype='advisory' AND granted")
  [[ -n "$owner" ]] && break
  sleep .2
done
[[ -n "$owner" ]]
run=(env -i PATH="$PATH" HOME="$work" DATABASE_URL="postgres://postgres:disposable-test@127.0.0.1:$port/postgres"
  ASTER_ENGINES='fixture;mock;local' ASTER_CATALOGS='fixture;mock;local'
  ASTER_BIND=127.0.0.1:0 ASTER_METRICS_BIND=127.0.0.1:0 ASTER_NOTEBOOK_DIR="$work/books")
bin=${CARGO_TARGET_DIR:-target}/debug
"${run[@]}" "$bin/aster-server" >"$work/server.log" 2>&1 &
children+=("$!")
"${run[@]}" "$bin/aster-controller" >"$work/controller.log" 2>&1 &
children+=("$!")
for _ in {1..60}; do
  state=$(sql "SELECT count(*), to_regclass('grants') IS NULL FROM pg_locks WHERE locktype='advisory' AND NOT granted")
  [[ "$state" == '2|t' || "$state" == *'|f' ]] && break
  sleep .25
done
if [[ "$state" != '2|t' ]]; then
  echo "Expected two waiters and no grants table, got $state" >&2
  exit 1
fi
sql "SELECT pg_terminate_backend($owner)" >/dev/null
wait "$holder" || true
for _ in {1..60}; do
  kill -0 "${children[@]}"
  if [[ $(sql "SELECT to_regclass('engines') IS NOT NULL AND to_regclass('notebook_owners') IS NOT NULL") == t ]] &&
     [[ $(sql "SELECT count(*) FROM engines WHERE id='fixture'") == 1 ]]; then
    echo 'metadata bootstrap OK'
    exit 0
  fi
  sleep .25
done
echo 'Expected server schema and a reconciled engine' >&2
exit 1
