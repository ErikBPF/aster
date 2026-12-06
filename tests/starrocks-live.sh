#!/usr/bin/env bash
# Disposable StarRocks HTTP SQL API smoke. Never touches a standing cluster:
# one loopback-bound container, removed on exit.
set -euo pipefail

cd "$(dirname "$0")/.."
image="docker.io/starrocks/allin1-ubuntu:4.1.8@sha256:9e529a11d3cfa878cf95b025376bb7cce06db56a9e3854537a33a52c7af568a4"
port=$(python3 - <<'PY'
import socket
with socket.socket() as sock:
    sock.bind(("127.0.0.1", 0))
    print(sock.getsockname()[1])
PY
)
name="aster-starrocks-$(date +%s)-$$"
cleanup() {
  docker rm -f "$name" >/dev/null 2>&1 || true
}
trap cleanup EXIT

docker run -d --name "$name" -p "127.0.0.1:${port}:8030" "$image" >/dev/null
for _ in $(seq 1 90); do
  if curl -sf --max-time 2 "http://127.0.0.1:${port}/api/health" >/dev/null 2>&1; then
    break
  fi
  sleep 2
done
curl -sf --max-time 5 "http://127.0.0.1:${port}/api/health" >/dev/null

# FE health can answer before the HTTP SQL API can execute. Warm it with one
# scalar query until it succeeds; this is setup, not the assertion.
for _ in $(seq 1 90); do
  if curl -sf --max-time 10 -u 'root:' -H 'content-type: application/json' \
      -d '{"query":"SELECT 1;"}' \
      "http://127.0.0.1:${port}/api/v1/catalogs/default_catalog/sql" >/dev/null 2>&1; then
    break
  fi
  sleep 2
done

ASTER_STARROCKS_ENDPOINT="http://127.0.0.1:${port}" \
  devenv shell -- cargo test -p aster-engines --test starrocks_live \
    -- --ignored --exact --nocapture
echo 'starrocks-live-validation OK'
