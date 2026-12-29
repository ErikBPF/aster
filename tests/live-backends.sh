#!/usr/bin/env bash
# Binding for tests/e2e/live-backends.feature.
#
# These are tooling assertions, so they are checked here instead of through a
# Gherkin runner: every check prints what it verified and any failure exits
# non-zero. Unlike the other scripts they need a reachable cluster, a built
# server binary and three port-forwards, so they are run explicitly and are not
# part of `just ci`:
#
#   just e2e compute            # provision, run, clean up
#
# Against another cluster, set ASTER_LIVE_CONTEXT (and the namespace/port
# overrides below).
set -euo pipefail

cd "$(dirname "$0")/.."

context=${ASTER_LIVE_CONTEXT:-aster}
trino_namespace=${ASTER_LIVE_TRINO_NAMESPACE:-trino}
spark_namespace=${ASTER_LIVE_SPARK_NAMESPACE:-spark-jobs}
starrocks_namespace=${ASTER_LIVE_STARROCKS_NAMESPACE:-starrocks}
gateway_port=${ASTER_LIVE_GATEWAY_PORT:-18092}
spark_port=${ASTER_LIVE_SPARK_PORT:-15092}
starrocks_port=${ASTER_LIVE_STARROCKS_PORT:-18032}
server_port=${ASTER_LIVE_SERVER_PORT:-18090}
binary=${ASTER_SERVER_BIN:-target/debug/aster-server}

for port in "$gateway_port" "$spark_port" "$starrocks_port" "$server_port"; do
  [[ $port =~ ^[1-9][0-9]{0,4}$ && $port -le 65535 ]] || {
    echo "invalid live test port" >&2
    exit 2
  }
done

work=$(mktemp -d)
pids=()
cleanup() {
  for pid in ${pids[@]+"${pids[@]}"}; do
    kill "$pid" 2>/dev/null || true
  done
  rm -rf "$work"
}
trap cleanup EXIT

failures=0
checkpoint() {
  if (( failures == 0 )); then echo "E2E_CASE compute_$1"; fi
}
ok() { echo "ok: $1"; }
bad() {
  echo "FAIL: $1" >&2
  failures=$((failures + 1))
}
check() {
  local description="$1"
  shift
  if "$@" >/dev/null 2>&1; then ok "$description"; else bad "$description"; fi
}

# A successful probe on an occupied port could belong to a different process.
wait_for_listener() {
  local pid=$1 log=$2 message=$3
  for _ in $(seq 1 60); do
    kill -0 "$pid" 2>/dev/null || break
    grep -Fq "$message" "$log" && return 0
    sleep 1
  done
  echo "listener failed to start: $message" >&2
  return 1
}

forward() {
  local namespace=$1 service=$2 port=$3 remote=$4
  local log="$work/$service.log"
  kubectl --context "$context" -n "$namespace" wait --timeout=600s \
    --for=create --for='jsonpath={.subsets[0].addresses[0].ip}' "endpoints/$service"
  kubectl --context "$context" -n "$namespace" port-forward --address 127.0.0.1 \
    "svc/$service" "$port:$remote" >"$log" 2>&1 &
  pids+=($!)
  wait_for_listener "$!" "$log" "Forwarding from 127.0.0.1:$port ->"
}

# One query attempt as a signed-in subject; writes the body, prints the status.
query() {
  local subject="$1" roles="$2" body="$3" out="$4"
  curl -s --max-time 180 -o "$out" -w '%{http_code}' \
    -X POST "http://127.0.0.1:${server_port}/api/query" \
    -H 'content-type: application/json' \
    -b "aster_subject=${subject}" -b "aster_roles=${roles}" \
    -d "$body"
}

# A 200 whose body matches the jq filter counts as a pass.
query_check() {
  local description="$1" subject="$2" roles="$3" body="$4" filter="$5"
  local status
  status=$(query "$subject" "$roles" "$body" "$work/query.json")
  if [ "$status" = 200 ] && jq -e "$filter" "$work/query.json" >/dev/null 2>&1; then
    ok "$description"
  else
    bad "$description (status ${status})"
  fi
}

gateway_backends_lab_only() {
  curl -s --max-time 30 "http://127.0.0.1:${gateway_port}/gateway/backend/active" \
    >"$work/backends.json" &&
    jq -e 'length == 1 and .[0].name == "trino-lab" and .[0].routingGroup == "lab"' \
      "$work/backends.json" >/dev/null
}

# Spark can be downloading Iceberg jars, and the FE can be healthy before SQL
# works. Readiness attempts are distinct from the scenario SQL in the audit.
wait_for_sql() {
  local engine=$1 status deadline=$((SECONDS + 600))
  while (( SECONDS < deadline )); do
    status=$(query alice editor "{\"engine\":\"$engine\",\"sql\":\"select 1 as ready\"}" "$work/probe.json")
    if [[ $status == 200 ]] && jq -e '.rows == [[1]]' "$work/probe.json" >/dev/null; then
      return 0
    fi
    sleep 3
  done
  echo "timed out waiting for SQL on $engine" >&2
  return 1
}

test -x "$binary" || {
  echo "build the server first (just build) or set ASTER_SERVER_BIN" >&2
  exit 2
}

forward "$trino_namespace" trino-gateway "$gateway_port" 8080
forward "$spark_namespace" spark-connect-aster "$spark_port" 15002
forward "$starrocks_namespace" starrocks-fe "$starrocks_port" 8030

env -i PATH="$PATH" HOME="$work" RUST_LOG=info ASTER_METRICS_BIND="" \
ASTER_NOTEBOOK_DIR="$work/books" ASTER_CONTRACTS_DIR="$work/contracts" \
ASTER_BIND="127.0.0.1:${server_port}" \
ASTER_ENGINES="trino-gw;trino;http://127.0.0.1:${gateway_port};lab,trino-fallback;trino;http://127.0.0.1:${gateway_port};absent,spark-live;spark;http://127.0.0.1:${spark_port},starrocks;starrocks;http://127.0.0.1:${starrocks_port};;root:" \
ASTER_CATALOG_BINDINGS="polaris;trino-gw;polaris;unprotected,polaris;trino-fallback;polaris;unprotected,polaris;spark-live;polaris;unprotected,polaris;starrocks;default_catalog;unprotected" \
ASTER_GRANTS="alice:trino-gw,alice:trino-fallback,alice:spark-live,alice:starrocks" \
"$binary" >"$work/server.log" 2>&1 &
pids+=($!)

wait_for_listener "$!" "$work/server.log" "aster-server listening on 127.0.0.1:$server_port"
for engine in trino-gw spark-live starrocks; do
  wait_for_sql "$engine"
done

# --- a cell runs on Trino through the gateway --------------------------------
query_check "trino through the gateway returns the tpch row count" \
  alice editor '{"engine":"trino-gw","sql":"select count(*) as n from tpch.tiny.orders"}' \
  '.columns[0].name == "n" and .rows == [[15000]] and (.truncated | not)'

checkpoint trino

# --- a cell runs on the Spark cluster ----------------------------------------
query_check "the spark cluster returns three rows" \
  alice editor '{"engine":"spark-live","sql":"select explode(sequence(1, 3)) as n"}' \
  '.columns[0].name == "n" and .rows == [[1],[2],[3]] and (.truncated | not)'

checkpoint spark

# --- a cell runs on StarRocks over its HTTP SQL API --------------------------
query_check "the StarRocks engine returns a scalar row" \
  alice editor '{"engine":"starrocks","sql":"select 1 as n"}' \
  '.columns[0].name == "n" and .rows == [[1]] and (.truncated | not)'

checkpoint starrocks

# --- the routing group reaches the gateway -----------------------------------
query_check "the lab routing group returns one row" \
  alice editor '{"engine":"trino-gw","sql":"select 1"}' '.rows == [[1]]'
check "the gateway lists exactly one active backend in routing group lab" \
  gateway_backends_lab_only

checkpoint routing

# --- an absent routing group falls back instead of refusing ------------------
# Use the Trino adapter to follow the gateway's nextUri pages until completion.
query_check "an absent routing group is answered from the default group" \
  alice editor '{"engine":"trino-fallback","sql":"select 1"}' '.rows == [[1]]'

checkpoint fallback

# --- a subject without a grant is refused and the refusal is audited ---------
status=$(query bob editor '{"engine":"trino-gw","sql":"select 1"}' "$work/refused.json")
check "an ungranted subject is refused with 403" test "$status" = 403
check "the refusal names the missing grant" grep -qi grant "$work/refused.json"

# --- all live runs are audited ----------------------------------------------
curl -s --max-time 30 -o "$work/audit.json" \
  -b 'aster_subject=bob' -b 'aster_roles=admin' \
  "http://127.0.0.1:${server_port}/api/audit"
check "the audit trail lists a successful trino run for alice" \
  jq -e 'any(.[]; .subject == "alice" and .engine == "trino-gw" and .sql == "select count(*) as n from tpch.tiny.orders" and .ok)' "$work/audit.json"
check "the audit trail lists a successful spark run for alice" \
  jq -e 'any(.[]; .subject == "alice" and .engine == "spark-live" and .sql == "select explode(sequence(1, 3)) as n" and .ok)' "$work/audit.json"
check "the audit trail lists a successful StarRocks run for alice" \
  jq -e 'any(.[]; .subject == "alice" and .engine == "starrocks" and .sql == "select 1 as n" and .ok)' "$work/audit.json"
checkpoint audit
check "the audit trail lists bob's refusal" \
  jq -e 'any(.[]; .subject == "bob" and .engine == "trino-gw" and .sql == "select 1" and .ok == false)' "$work/audit.json"

checkpoint refusal

if [ "$failures" -ne 0 ]; then
  echo "${failures} live check(s) failed; server log:" >&2
  tail -20 "$work/server.log" >&2
  exit 1
fi
echo "live-backends OK"
