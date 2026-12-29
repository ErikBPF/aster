"""Check the disposable demo without contacting a Kubernetes API."""
import json
import os
from pathlib import Path
import subprocess
import tempfile

import yaml

here = Path(__file__).resolve().parent
with tempfile.TemporaryDirectory() as work:
    path = Path(work)
    registration = path / "registration.json"
    registration.write_text(json.dumps({"groups": {"aster-editors": "editors", "aster-maintainers": "maintainers"}}))
    env = dict(os.environ, ASTER_DEMO_REGISTRATION=str(registration), ASTER_DEMO_EVIDENCE=work,
               ASTER_KUBE_CONTEXT="aster-demo", KUBECONFIG=str(path / "config"))
    stub = path / "kubectl"
    stub.write_text('#!/bin/sh\ntouch "$ASTER_DEMO_EVIDENCE/called"\nexit 1\n')
    stub.chmod(0o700)
    result = subprocess.run(["python3", "tests/benchmark-demo-browser.py", "--disposable"],
                            env=dict(env, PATH=work + os.pathsep + env["PATH"]), capture_output=True)
    assert b"disposable" in result.stderr and result.returncode and not (path / "called").exists(), "disposable browser must reject aster-demo before kubectl"
    rendered = subprocess.run(["python3", here / "bootstrap.py", "render"], capture_output=True)
    assert rendered.returncode == 0, "benchmark identity infrastructure must render"
    resources = list(yaml.safe_load_all(rendered.stdout))
    assert all(r["kind"] != "Secret" and r["metadata"]["namespace"] == "aster-authentik" for r in resources)
    service = next(r["spec"] for r in resources if r["metadata"]["name"] == "authentik-demo-server")
    assert "clusterIP" not in service and service["ports"][0]["port"] == 80
    deployments = [r["spec"]["template"]["spec"] for r in resources if r["kind"] == "Deployment"]
    assert len(deployments) == 4
    assert b"sim-" not in rendered.stdout and b"sslip.io" not in rendered.stdout

    manifest = subprocess.check_output(["bash", here / "render.sh"], env=env)
    server = next(r for r in yaml.safe_load_all(manifest) if r["metadata"]["name"] == "aster-server" and r["kind"] == "Deployment")
    app, proxy = server["spec"]["template"]["spec"]["containers"]
    assert app["image"] == "aster-server:local" and app["imagePullPolicy"] == "Never"
    assert proxy["name"] == "authentik-proxy"
    refs = {var["name"]: var["valueFrom"]["secretKeyRef"]["name"] for var in app["env"] if "valueFrom" in var}
    assert refs["ASTER_OIDC_CLIENT_SECRET"] == "aster-authentik-demo-client"
    assert refs["ASTER_AUTHENTIK_READ_TOKEN"] == "aster-authentik-demo-reader"
    for context in ("aster-demo", "production", "aster-e2e-00000000"):
        result = subprocess.run(["bash", here / "run.sh", context], env=dict(env, KUBECONFIG=str(path / "config")),
                                capture_output=True)
        assert result.returncode and b"disposable" in result.stderr
print("BENCHMARK_INFRA_OK")
