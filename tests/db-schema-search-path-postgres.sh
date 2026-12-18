#!/usr/bin/env bash
# Binding for crates/server/features/db-schema-search-path.feature: runs migration 0004
# as a role whose schema is not public and which has no right to public, then checks the
# registration is carried over. No cluster is needed; the PostgreSQL is disposable.
set -euo pipefail
cd "$(dirname "$0")/.."

name="aster-search-path-pg-$RANDOM-$$"
cleanup() { podman rm -fv "$name" >/dev/null 2>&1 || true; }
trap cleanup EXIT

podman run -d --name "$name" -e POSTGRES_PASSWORD=disposable-test \
  -p 127.0.0.1::5432 docker.io/library/postgres:17-alpine >/dev/null
ready=0
for _ in $(seq 1 60); do
  if podman exec "$name" pg_isready -h 127.0.0.1 -U postgres >/dev/null 2>&1; then
    ready=1
    break
  fi
  sleep 1
done
test "$ready" -eq 1

psql_super() { podman exec -i -e PGPASSWORD=disposable-test "$name" psql -v ON_ERROR_STOP=1 -U postgres "$@"; }
psql_app() { podman exec -i -e PGPASSWORD=app-test "$name" psql -v ON_ERROR_STOP=1 -U app -d postgres "$@"; }

# The shape the platform's PostgreSQL module creates: a role with a schema of its own,
# the role's search_path set to it, and no right to public.
psql_super -q -c "CREATE ROLE app LOGIN PASSWORD 'app-test';"
psql_super -q -c "CREATE SCHEMA app AUTHORIZATION app;"
psql_super -q -c "ALTER ROLE app SET search_path = app;"
psql_super -q -c "REVOKE ALL ON SCHEMA public FROM PUBLIC;"

# The role must genuinely be unable to use public, or the test below proves nothing.
if psql_app -q -c "SELECT to_regclass('public.llm_configs')" >/dev/null 2>&1; then
  echo 'the role can still use public; the fixture does not reproduce the deployment' >&2
  exit 1
fi

# A registration the retirement of llm_configs has to carry over.
psql_app -q -c "CREATE TABLE llm_configs (subject TEXT PRIMARY KEY, base_url TEXT, model TEXT, api_key TEXT);"
psql_app -q -c "INSERT INTO llm_configs VALUES ('alice', 'http://models.example.invalid', 'model', 'secret');"

podman exec -i -e PGPASSWORD=app-test "$name" \
  psql -v ON_ERROR_STOP=1 -q -U app -d postgres <migrations/0004_llm_helpers.sql

carried=$(psql_app -tA -c "SELECT subject || '|' || id || '|' || base_url FROM llm_helpers")
if [ "$carried" != "alice|default|http://models.example.invalid" ]; then
  echo "migration did not carry the registration over: '$carried'" >&2
  exit 1
fi

if psql_app -tA -c "SELECT to_regclass('llm_configs')" | grep -qv '^$'; then
  echo 'migration left llm_configs in place' >&2
  exit 1
fi

echo 'db-schema-search-path OK'
