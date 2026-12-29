"""Exercise the real launcher with recording clients, without a Kubernetes connection."""
import os
from pathlib import Path
import re
import subprocess
import tempfile

import yaml

if not __debug__:
    raise SystemExit("Require Python assertions")


def check_backends():
    config = yaml.safe_load(subprocess.check_output(["devspace", "print", "--skip-info", "-p", "local"]))
    pipelines = config["pipelines"]
    assert "backends" in pipelines, "missing reusable backend pipeline"
    assert pipelines["deploy"]["run"].splitlines() == ["run_pipelines backends", "create_deployments aster"]
    deployments = [item for line in pipelines["backends"]["run"].splitlines()
                   if line.startswith("create_deployments ") for item in line.split()[1:]]
    assert deployments == ["namespaces", "polaris", "trino", "trino-gateway", "tpch",
                           "starrocks", "yunikorn", "spark-operator", "spark-connect"]
    assert set(deployments) <= config["deployments"].keys()
    spark = yaml.safe_load(Path("k8s/stack/spark-connect.yaml").read_text())
    driver = spark["spec"]["server"]["template"]["spec"]["containers"][0]
    assert driver.get("readinessProbe", {}).get("tcpSocket", {}).get("port") == 15002, "Spark endpoint published before Connect listens"
    print("TOOLING_PASS e2e_backends")


check_backends()


def launch(suite, mode="ok"):
    with tempfile.TemporaryDirectory() as directory:
        work = Path(directory)
        original = work / "ambient"
        original.write_text("untouched")
        for tool in ("minikube", "kubectl", "cargo", "devspace", "just", "podman"):
            client = work / tool
            client.write_text("""#!/usr/bin/env bash
set -eu
echo "${0##*/} $* $KUBECONFIG" >>"$TRACE"
if [[ ${0##*/} == minikube && $1 == delete && $MODE == cleanup ]]; then exit 1; fi
if [[ ${0##*/} == kubectl && $* == "config current-context" ]]; then
    if [[ $MODE == mismatch ]]; then echo other; else echo "$ASTER_KUBE_CONTEXT"; fi
fi
""")
            client.chmod(0o700)
        for probe in ("tests/live-backends.sh", "tests/e2e/catalog/run.sh", "tests/e2e/benchmark/run.sh", "tests/e2e/starrocks/run.sh"):
            file = work / probe
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text('echo "$0 $*" >>"$TRACE"\nif [[ $MODE == failure ]]; then exit 42; fi\n')
        (work / "devspace.yaml").touch()
        (work / "tests/e2e/verify.sh").write_text('shift\nexec "$@"\n')
        trace = work / "trace"
        trace.touch()
        script = Path("tests/e2e/run.sh").resolve()
        result = subprocess.run(["bash", script, suite], cwd=work, capture_output=True, text=True,
                                env=dict(os.environ, PATH=f"{work}:{os.environ['PATH']}", TRACE=str(trace),
                                         KUBECONFIG=str(original), TMPDIR=directory, MODE=mode, CONTAINER_ENGINE="podman"))
        calls = trace.read_text().splitlines()
        assert original.read_text() == "untouched"
        if suite == "invalid":
            assert result.returncode and not calls
            return
        assert calls and calls[0].startswith("minikube start "), "expected a new minikube profile"
        config = Path(calls[0].split()[-1])
        profile = config.parent.name
        assert re.fullmatch("aster-e2e-[a-f0-9]{8}", profile)
        assert all(line.endswith(str(config)) for line in calls if not line.startswith("tests/"))
        assert not config.exists()
        assert calls[-1] == f"minikube delete --profile={profile} {config}"
        if mode == "cleanup":
            assert result.returncode and "E2E_PASS" not in result.stdout and "Cleanup failed" in result.stderr
            return
        assert any(line.startswith("just polaris-delta-validation ") for line in calls) == (suite == "catalog")
        if mode == "mismatch":
            assert result.returncode and len(calls) == 3
            return
        assert result.returncode == (42 if mode == "failure" else 0), result.stderr
        probes = [line.split()[0] for line in calls if line.startswith("tests/")]
        assert probes == ["tests/live-backends.sh" if suite == "compute" else f"tests/e2e/{suite}/run.sh"]
        if suite not in ("benchmark", "starrocks"):
            assert any(f"devspace run-pipeline backends --kube-context {profile}" in line for line in calls)
        else:
            assert any(line.startswith("just build-minikube ") for line in calls)


for selected in ("invalid", "starrocks", "compute", "catalog", "benchmark"):
    launch(selected)
print("TOOLING_PASS e2e_select")
launch("compute", "mismatch")
launch("compute", "failure")
launch("compute", "cleanup")
print("TOOLING_PASS e2e_cleanup")
for check in ("check_identity.py", "check-contracts.py"):
    subprocess.run(["python3", "-B", f"tests/e2e/starrocks/{check}"], check=True)
for suite in ("catalog", "benchmark"):
    subprocess.run(["python3", "-B", f"tests/e2e/{suite}/check.py"], check=True)

# An empty or partial report cannot pass, even if the probe exited successfully.
for report in ("", "E2E_CASE compute_trino", "E2E_CASE compute_spark\nE2E_CASE compute_spark"):
    result = subprocess.run(["bash", "tests/e2e/verify.sh", "compute", "echo", report], capture_output=True)
    assert result.returncode and b"Incomplete or duplicate" in result.stderr
