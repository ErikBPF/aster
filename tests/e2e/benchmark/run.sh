#!/usr/bin/env bash
# Called from the project root after the disposable profile loads aster-server:local.
set -euo pipefail
here=tests/e2e/benchmark
bash tests/e2e/guard.sh "${1:-}"
export ASTER_KUBE_CONTEXT="$1"
unset ASTER_DEMO_NOTEBOOK PYTHONOPTIMIZE
umask 077
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export ASTER_DEMO_REGISTRATION="$work/registration.json" ASTER_DEMO_EVIDENCE="$work"
k=(kubectl --context "$1")
python3 tests/benchmark-bundle.py contracts/benchmark-catalog
"${k[@]}" create namespace aster-authentik
"${k[@]}" create namespace aster
cp "$here/devspace.yaml" k8s/benchmark/trino.yaml "$work/"
python3 "$here/bootstrap.py" render > "$work/identity.yaml"
python3 "$here/bootstrap.py" secrets
(cd "$work" && devspace deploy --kube-context "$1" --namespace default --no-warn)
"${k[@]}" -n aster-authentik rollout status deployment/authentik-server --timeout=600s
python3 "$here/bootstrap.py" register
bash "$here/render.sh" | "${k[@]}" -n aster create -f -
for name in benchmark-trino aster-server; do
    "${k[@]}" -n aster rollout status deployment/"$name" --timeout=600s
done
python3 tests/benchmark-demo-browser.py --disposable
