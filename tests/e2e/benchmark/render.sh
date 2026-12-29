#!/usr/bin/env bash
# A clean checkout lacks the ignored Valkey archive. The chart gate owns
# dependency resolution and runs with a private Helm home.
set -euo pipefail
if ! helm dependency list charts/aster | grep -Eq '^valkey[[:space:]].*[[:space:]]ok[[:space:]]*$'; then
    just chart-lint >&2
fi
helm template aster charts/aster -n aster -f k8s/benchmark/values.yaml -f tests/e2e/benchmark/values.yaml \
    | python3 k8s/benchmark/post-render.py
