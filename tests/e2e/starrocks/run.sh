#!/usr/bin/env bash
set -euo pipefail
context=$1
bash tests/e2e/guard.sh "$context"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
k=(kubectl --context "$context" -n aster)
example=examples/starrocks-authentik-polaris
cp -r "$example"/{devspace.yaml,k8s} "$work/"
python3 tests/e2e/starrocks/identity.py render <"$example/k8s/polaris.yaml" >"$work/k8s/polaris.yaml"
(cd "$work" && devspace run-pipeline backends --kube-context "$context" --namespace default --no-warn)
python3 tests/e2e/starrocks/contracts.py "$context" "$work/bundle" >"$work/receipt.json"
"${k[@]}" create configmap aster-odcs --from-file="$work/bundle/manifest.json" \
    --from-file="$work/bundle/bindings.json" --from-file="$work/bundle/compiled/sales.yaml"
python3 tests/e2e/starrocks/render.py "$work/receipt.json" | "${k[@]}" apply -f -
"${k[@]}" rollout status deployment/aster-server --timeout=300s
just sim-setup
python3 tests/e2e/starrocks/identity.py "$context"
just sim-e2e starrocks
