#!/usr/bin/env bash
set -euo pipefail
context=${1:-}
refuse() { echo "Expected a disposable E2E cluster" >&2; exit 1; }
[[ $context =~ ^aster-e2e-[a-f0-9]{8}$ && ${KUBECONFIG:-} == /*/"$context"/config && $KUBECONFIG != *:* ]] || refuse
[[ $(kubectl config current-context) == "$context" ]] || refuse
[[ $(kubectl --context "$context" get namespace kube-system -o 'jsonpath={.metadata.annotations.aster\.local/e2e-profile}') == "$context" ]] || refuse
