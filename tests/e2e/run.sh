#!/usr/bin/env bash
set -euo pipefail
unset PYTHONOPTIMIZE DEVSPACE_CONFIG DEVSPACE_PROFILE DEVSPACE_KUBECONFIG
export NO_PROXY="localhost,127.0.0.1,${NO_PROXY:-}"
export no_proxy="localhost,127.0.0.1,${no_proxy:-}"
case ${1:-} in
  starrocks|compute|benchmark|catalog) suite=$1 ;;
  *) echo "usage: just e2e starrocks|compute|benchmark|catalog" >&2; exit 2 ;;
esac

# Never switch the developer's context or adopt an existing Minikube profile.
profile=aster-e2e-$(python3 -c 'import secrets; print(secrets.token_hex(4))')
engine=${CONTAINER_ENGINE:-podman}
case $engine in
  podman) export MINIKUBE_ROOTLESS=true
          export CONTAINERS_CONF_OVERRIDE=${CONTAINERS_CONF_OVERRIDE:-$PWD/examples/starrocks-authentik-polaris/containers.conf} ;;
  docker) ;;
  *) echo "expected podman or docker" >&2; exit 2 ;;
esac
work=$(mktemp -d)
export MINIKUBE_HOME="$work/$profile" KUBECONFIG="$work/$profile/config"
export ASTER_MINIKUBE_PROFILE="$profile" ASTER_KUBE_CONTEXT="$profile"
mkdir -p "$MINIKUBE_HOME/.minikube"
# Reuse downloaded images and binaries only. Profiles and certificates stay private.
if [[ -d $HOME/.minikube/cache ]]; then
    ln -s "$HOME/.minikube/cache" "$MINIKUBE_HOME/.minikube/cache"
fi
network_pid=
cleanup() {
    if [[ -n $network_pid ]]; then
        kill "$network_pid" 2>/dev/null || true
        wait "$network_pid" || true
    fi
    if ! minikube delete --profile="$profile"; then
        echo "Cleanup failed. Retry with MINIKUBE_HOME=$MINIKUBE_HOME KUBECONFIG=$KUBECONFIG minikube delete --profile=$profile" >&2
        exit 1
    fi
    rm -rf "$work"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
minikube start --profile="$profile" --driver="$engine" --container-runtime=containerd \
    --cpus="${ASTER_STACK_CPUS:-8}" --memory="${ASTER_STACK_MEMORY:-32768}"
[[ $(kubectl config current-context) == "$profile" ]] || { echo "Unexpected context" >&2; exit 1; }
k=(kubectl --context "$profile")
"${k[@]}" annotate namespace kube-system "aster.local/e2e-profile=$profile"

# Rootless Podman bridges can lack a default route. Give only this node
# outbound access, with no published ports or changes to shared NAT rules.
registry=(curl -4sS --max-time 10 -o /dev/null https://registry.k8s.io/)
if [[ $engine == podman ]] && ! podman exec "$profile" "${registry[@]}"; then
    node=$(podman inspect --format '{{.State.Pid}}' "$profile")
    pasta=$(podman info --format '{{.Host.Pasta.Executable}}')
    "$pasta" -f --userns "/proc/$node/ns/user" --netns "/proc/$node/ns/net" \
        --config-net -I e2e0 -4 -a 10.88.42.2/24 -g 10.88.42.1 --no-map-gw \
        -t none -u none -T none -U none &
    network_pid=$!
    podman exec "$profile" "${registry[@]}" --retry 3 --retry-all-errors
fi
"${k[@]}" wait --for=condition=Ready node/"$profile" --timeout=300s

if [[ $suite == catalog ]]; then
    just polaris-delta-validation
fi
if [[ $suite == benchmark || $suite == starrocks ]]; then
    just build-minikube
    bash tests/e2e/verify.sh "$suite" bash "tests/e2e/$suite/run.sh" "$profile"
else
    # Keep DevSpace's per-project context cache separate from normal development.
    cp devspace.yaml "$work/"
    ln -s "$PWD/k8s" "$work/k8s"
    (cd "$work" && devspace run-pipeline backends --kube-context "$profile" --namespace default --no-warn)
    "${k[@]}" -n trino wait --for=condition=complete job/trino-gateway-register-backend --timeout=600s
    "${k[@]}" -n spark-jobs wait --for=create svc/spark-connect-aster --timeout=600s
    cargo build --locked --workspace --bin aster-server
    export ASTER_SERVER_BIN="${CARGO_TARGET_DIR:-target}/debug/aster-server"
    if [[ $suite == catalog ]]; then
        bash tests/e2e/verify.sh catalog bash tests/e2e/catalog/run.sh "$profile"
    else
        export ASTER_LIVE_CONTEXT="$profile"
        bash tests/e2e/verify.sh compute bash tests/live-backends.sh
    fi
fi
trap - EXIT
cleanup
echo "E2E_PASS $suite"
