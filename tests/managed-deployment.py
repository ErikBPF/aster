"""Exercise the module, rendered release and server offline with disposable state."""
import hashlib
import http.client
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess as sp
import sys
import tempfile
import time

import yaml


SERVER = Path(sys.argv[1]).resolve()
CLI = os.getenv("TERRAFORM_BIN", "tofu")
ADMIN = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
USER = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"
POLICY = {
    "revision": "r7",
    "groups": {
        ADMIN: {"profile": "admin", "catalogs": [], "compute": [], "ai": []},
        USER: {"profile": "user", "catalogs": ["sales"],
               "compute": [{"catalog": "sales", "engine": "east"}],
               "ai": [{"model": "summary", "action": "chat"}]},
    },
    "models": {"summary": {"model": "summary-v1", "base_url": "https://ai.example.invalid/v1",
                            "token_env": "ASTER_AI_TOKEN_SUMMARY"}},
}


def plan(tmp, policy):
    (tmp / "terraform.tfvars.json").write_text(json.dumps({"policy": policy}))
    sp.run([CLI, "plan", "-input=false", "-out=plan"], cwd=tmp, stdout=sp.DEVNULL, check=True)
    result = json.loads(sp.check_output([CLI, "show", "-json", "plan"], cwd=tmp))
    return result["planned_values"]["outputs"]["helm_values"]["value"]


def group_grants(tmp):
    shutil.copy("terraform/access-policy/main.tf", tmp)
    sp.run([CLI, "init", "-backend=false", "-input=false"], cwd=tmp, check=True, stdout=sp.DEVNULL)
    values = plan(tmp, POLICY)
    assert values == plan(tmp, POLICY)
    managed = values["server"]["managedAccess"]
    raw = managed["policyJson"].encode()
    assert json.loads(raw) == {"version": 1, **POLICY}, "module changed grants or model references"
    assert hashlib.sha256(raw).hexdigest() == managed["sha256"]
    path = tmp / "policy.json"
    path.write_bytes(raw)
    assert sp.check_output([SERVER, "--check-access-policy", path]).strip() == b"ACCESS_POLICY_OK"
    revoked = plan(tmp, {**POLICY, "groups": {ADMIN: POLICY["groups"][ADMIN]}})
    new = revoked["server"]["managedAccess"]
    assert new["sha256"] != managed["sha256"]
    assert json.loads(new["policyJson"])["groups"] == {ADMIN: POLICY["groups"][ADMIN]}
    return values, revoked


def render(values, reject=False):
    result = sp.run(["helm", "template", "demo", "charts/aster", "-f", "-"],
                    input=json.dumps(values), capture_output=True, text=True)
    if reject:
        assert result.returncode != 0, "chart accepted unsafe values"
        assert "private-canary" not in result.stderr + result.stdout
        return
    assert result.returncode == 0, result.stderr
    docs = [doc for doc in yaml.safe_load_all(result.stdout) if doc]
    pod = next(d for d in docs if d["kind"] == "Deployment" and d["metadata"]["name"] == "demo-server")
    spec = pod["spec"]["template"]["spec"]
    container, = spec["containers"]
    env = {item["name"]: item for item in container["env"]}
    assert len(env) == len(container["env"])
    return docs, spec, container, env


def release(values):
    return {
        "server": {
            "identity": {"kind": "oidc", "issuer": "https://id.example.invalid/",
                         "userUuidClaim": "uuid", "clientSecretSecretName": "oidc"},
            "catalogBindings": "sales;east;sales;protected",
            "managedAccess": {**values["server"]["managedAccess"],
                              "authentikApiOrigin": "https://id.example.invalid",
                              "secretName": "managed", "editorGroupUuid": USER},
        },
        "engines": [{"id": "east", "kind": "trino", "endpoint": "https://east.example.invalid",
                     "passthroughCaConfigMap": "east-ca"}],
        "catalogs": [{"id": "sales", "kind": "polaris", "endpoint": "https://catalog.example.invalid",
                      "catalog": "sales", "protected": True}],
    }


def boot(tmp, env):
    # Use the rendered inventory and policy with local files and in-memory stores.
    ca = tmp / "ca.crt"
    sp.run(["openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1",
            "-nodes", "-subj", "/CN=fixture", "-keyout", os.devnull, "-out", ca], check=True)
    settings = {k: v["value"] for k, v in env.items() if "value" in v}
    settings["ASTER_ENGINES"] = settings["ASTER_ENGINES"].replace("/etc/aster/trino-0/ca.crt", str(ca))
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    sp.run(["git", "init", "-q", tmp / "assets"], check=True)
    settings.update(ASTER_CATALOG_ASSETS_DIR=str(tmp / "assets"), ASTER_CONTRACTS_DIR=str(tmp / "contracts"))
    settings.update(PATH=os.environ["PATH"], HOME=str(tmp), ASTER_NOTEBOOK_DIR=str(tmp / "book"),
                    ASTER_ACCESS_POLICY_FILE=str(tmp / "policy.json"), ASTER_AUTHENTIK_READ_TOKEN="fixture",
                    ASTER_AI_TOKEN_SUMMARY="fixture", ASTER_BIND=f"127.0.0.1:{port}", ASTER_METRICS_BIND="")
    with sp.Popen([SERVER], cwd=tmp, env=settings) as proc:
        try:
            deadline = time.monotonic() + 15
            while time.monotonic() < deadline:
                assert proc.poll() is None, "server exited before readiness"
                try:
                    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=1)
                    conn.request("GET", "/readyz")
                    assert conn.getresponse().status == 200
                    break
                except ConnectionRefusedError:
                    time.sleep(0.05)
            else:
                raise AssertionError("server did not become ready")
        finally:
            proc.kill()
    for override, reason in (
        ({"ASTER_CATALOG_BINDINGS": "sales;east;sales;unprotected"}, b"invalid Trino delegation binding"),
        ({"ASTER_ENGINES": "east;trino;https://east.example.invalid"}, b"protected delegated Trino binding"),
        ({"ASTER_ACCESS_POLICY_SHA256": "0" * 64}, b"access policy digest mismatch"),
    ):
        result = sp.run([SERVER], cwd=tmp, env=settings | override, capture_output=True, timeout=10)
        assert result.returncode != 0 and reason in result.stderr, reason


def managed_deployment(tmp, values):
    config = release(values)
    _, spec, container, env = render(config)
    assert "ASTER_ACCESS_POLICY_FILE" in env, "managed policy missing from server"
    assert "ASTER_SHARED_MODELS_ENABLED" not in env and "ASTER_GRANTS" not in env
    assert env["ASTER_AUTHENTIK_EDITOR_GROUP_UUID"]["value"] == USER
    assert env["ASTER_AUTHENTIK_API_ORIGIN"]["value"] == "https://id.example.invalid"
    for key in ("ASTER_AUTHENTIK_READ_TOKEN", "ASTER_AI_TOKEN_SUMMARY"):
        assert env[key]["valueFrom"]["secretKeyRef"] == {"name": "managed", "key": key}
    assert env["ASTER_ENGINES"]["value"] == "east;trino;https://east.example.invalid;;;/etc/aster/trino-0/ca.crt;passthrough"
    assert {"name": "trino-0", "mountPath": "/etc/aster/trino-0", "readOnly": True} in container["volumeMounts"]
    assert {"name": "trino-0", "configMap": {"name": "east-ca"}} in spec["volumes"]
    registry = {"enabled": True, "allowedOrigins": "https://models.example.invalid",
                "activeKey": "v1", "keysetSecretName": "legacy-keys"}
    assert "ASTER_SHARED_MODELS_ENABLED" in render({"server": {"sharedModels": registry}})[3]
    for override in ({"identity": {"kind": "none"}}, {"sharedModels": registry}, {"simMode": True}):
        render({**config, "server": {**config["server"], **override}}, reject=True)
    config["server"]["managedAccess"]["personalModelActiveKey"] = "key-id"
    personal = render(config)[3]
    assert personal["ASTER_PERSONAL_MODEL_ACTIVE_KEY"]["value"] == "key-id"
    assert personal["ASTER_PERSONAL_MODEL_KEYS"]["valueFrom"]["secretKeyRef"]["name"] == "managed"
    boot(tmp, env)


def pinned_policy(values, revoked):
    assert "ASTER_ACCESS_POLICY_FILE" not in render({})[3]
    for invalid in ({}, None, {"sha256": "0" * 64}):
        render({"server": {"managedAccess": invalid}}, reject=True)
    stale = release(revoked)
    stale["server"]["managedAccess"]["sha256"] = values["server"]["managedAccess"]["sha256"]
    render(stale, reject=True)
    deny = {"version": 1, "revision": "r8", "groups": {}, "models": {}}
    for policy in (deny, {}, {**deny, "credentials": "private-canary"},
                   {**deny, "models": {"summary": {**POLICY["models"]["summary"], "key": "private-canary"}}},
                   {**deny, "groups": {USER: {**POLICY["groups"][USER], "ai": [
                       {"model": "summary", "action": "chat", "token": "private-canary"}]}}},
                   '{"broken":private-canary'):
        raw = policy if isinstance(policy, str) else json.dumps(policy)
        candidate = release(values)
        candidate["server"]["managedAccess"].update(policyJson=raw, sha256=hashlib.sha256(raw.encode()).hexdigest())
        render(candidate, reject=policy != deny)
    names = set()
    for item in (values, revoked):
        docs, spec, container, env = render(release(item))
        volume = next(v for v in spec["volumes"] if v["name"] == "access-policy")
        name = volume["configMap"]["name"]
        names.add(name)
        policy, = [d for d in docs if d["kind"] == "ConfigMap" and d["metadata"]["name"] == name]
        assert policy["immutable"] is True
        raw = policy["data"]["policy.json"]
        assert raw == item["server"]["managedAccess"]["policyJson"]
        assert hashlib.sha256(raw.encode()).hexdigest() == env["ASTER_ACCESS_POLICY_SHA256"]["value"]
        assert env["ASTER_ACCESS_POLICY_FILE"]["value"] == "/etc/aster/access/policy.json"
        assert {"name": "access-policy", "mountPath": "/etc/aster/access", "readOnly": True} in container["volumeMounts"]
    assert len(names) == 2


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("managed deployment checks require Python assertions")
    completed = []

    def check(test, scenario, *args):
        result = test(*args)
        completed.append((test.__name__, scenario))
        return result

    with tempfile.TemporaryDirectory() as directory:
        tmp = Path(directory)
        values, revoked = check(group_grants, "A release preserves exact grants and secret references", tmp)
        check(managed_deployment, "A managed release uses current identity and delegated compute", tmp, values)
        check(pinned_policy, "Changed bytes cannot reuse the previous pin", values, revoked)
    for script in ("chart-sim-mode", "protected-catalog-chart"):
        report = sp.check_output(["bash", f"tests/{script}.sh"], text=True)
        completed.extend(re.findall(r"^PASS (\w+) for (.+)$", report, re.M))
    index = Path("docs/behavior-index.md").read_text()
    names = re.findall(r"^- Tooling test `([^`]+)` for (.+)$", index, re.M)
    assert sorted(names) == sorted(completed)
    print("MANAGED_DEPLOYMENT_OK")
