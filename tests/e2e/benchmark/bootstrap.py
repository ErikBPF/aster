"""Create only disposable credentials. The chart receives a separate read-only identity."""
import base64
import importlib.util
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile
import time

import yaml

here = Path(__file__).resolve().parent
identity = "aster-authentik"
bootstrap = "authentik-demo-bootstrap"


def render():
    # Reuse simulator resources without its credentials, fixed IP or public DNS.
    source = Path("examples/starrocks-authentik-polaris/k8s/authentik.yaml")
    for resource in yaml.safe_load_all(source.read_text()):
        if resource["kind"] == "Secret":
            continue
        meta = resource["metadata"]
        meta["namespace"] = identity
        spec = resource["spec"]
        if resource["kind"] == "Deployment":
            container = spec["template"]["spec"]["containers"][0]
            if "envFrom" in container:
                container["envFrom"] = [{"secretRef": {"name": bootstrap}}]
                container["resources"]["limits"]["memory"] = "2Gi"
            for field in container.get("env", []):
                if field["name"] in ("AUTHENTIK_HOST", "AUTHENTIK_HOST_BROWSER"):
                    field["value"] = "http://localhost:8081"
                if "valueFrom" in field:
                    field["valueFrom"]["secretKeyRef"]["name"] = bootstrap
        if resource["kind"] == "Service" and meta["name"] == "authentik-server":
            meta["name"] = "authentik-demo-server"
            spec.pop("clusterIP", None)
            spec["ports"] = [{"name": "http", "port": 80, "targetPort": 9000}]
        yaml.safe_dump(resource, sys.stdout, explicit_start=True)


def secret(name, data, namespace="aster"):
    obj = {"apiVersion": "v1", "kind": "Secret", "metadata": {"name": name}, "stringData": data}
    subprocess.run(k + ["-n", namespace, "create", "-f", "-"], input=json.dumps(obj).encode(),
                   stderr=subprocess.DEVNULL, check=True)


def create_secrets():
    secret(bootstrap, {key: secrets.token_hex(32) for key in (
        "AUTHENTIK_SECRET_KEY", "AUTHENTIK_DB_PASSWORD", "AUTHENTIK_BOOTSTRAP_PASSWORD",
        "AUTHENTIK_BOOTSTRAP_TOKEN")}, identity)
    with tempfile.TemporaryDirectory() as work:
        cert, key = Path(work) / "tls.crt", Path(work) / "tls.key"
        subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
                        "-subj", "/CN=localhost", "-addext", "subjectAltName=DNS:localhost",
                        "-addext", "basicConstraints=critical,CA:FALSE",
                        "-out", cert, "-keyout", key], stderr=subprocess.DEVNULL, check=True)
        secret("aster-authentik-demo-tls", {"tls.crt": cert.read_text(), "ca.crt": cert.read_text(),
                                           "tls.key": key.read_text()})


def register(port):
    spec = importlib.util.spec_from_file_location("sim", "tests/authentik-sim-setup.py")
    sim = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(sim)
    sim.BASE = f"http://127.0.0.1:{port}"
    stored = subprocess.check_output(k + ["-n", identity, "get", "secret", bootstrap,
                                          "-o", "jsonpath={.data.AUTHENTIK_BOOTSTRAP_TOKEN}"])
    sim.TOKEN = base64.b64decode(stored).decode()
    sim.wait()
    for _ in range(90):
        if (sim.find("/api/v3/flows/instances/", slug="default-provider-authorization-implicit-consent")
                and sim.find("/api/v3/flows/instances/", slug="default-provider-invalidation-flow")
                and sim.find("/api/v3/crypto/certificatekeypairs/", name="authentik Self-signed Certificate")):
            break
        time.sleep(2)
    else:
        raise SystemExit("Authentik bootstrap did not finish")

    def post(endpoint, **body):
        return sim.request("/api/v3/" + endpoint + "/", method="POST", body=body)

    groups = {name: post("core/groups", name=name)["pk"] for name in ("aster-editors", "aster-maintainers")}
    credentials = {name: secrets.token_hex(24) for name in ("alice", "viewer")}
    users = {}
    for name, password in credentials.items():
        user = post("core/users", username=name, name=name, email=f"{name}@example.invalid",
                    groups=[groups["aster-editors"]] if name == "alice" else [])
        users[name] = {"pk": user["pk"]}
        post(f"core/users/{user['pk']}/set_password", password=password)
    secret("aster-authentik-demo-login", credentials)
    client = secrets.token_hex(32)
    mappings = [sim.mapping(name, "return {}") for name in ("openid", "profile", "email")]
    mappings.append(sim.mapping("aster_identity", "return {'aster_user_uuid': str(request.user.uuid), "
                                "'groups': [g.name for g in request.user.groups.all()]}"))
    provider = post("providers/oauth2", name="aster", client_id="aster", client_type="confidential",
                    authorization_flow=sim.auth_flow(), invalidation_flow=sim.invalidation_flow(),
                    client_secret=client, signing_key=sim.signing_key(), sub_mode="user_username",
                    include_claims_in_id_token=True, property_mappings=mappings,
                    grant_types=["authorization_code"],
                    redirect_uris=[{"matching_mode": "strict", "url": "http://localhost:8080/callback"}])
    sim.upsert_application(provider["pk"])
    secret("aster-authentik-demo-client", {"oidc_client_secret": client})

    role = post("rbac/roles", name="aster-identity-reader")["pk"]
    post(f"rbac/permissions/assigned_by_roles/{role}/assign",
         permissions=["authentik_core.view_user", "authentik_core.view_group"])
    reader = post("core/users", username="svc-aster-authentik-membership-reader", name="Aster reader",
                  type="service_account", roles=[role])
    token = post("core/tokens", identifier="aster-reader", intent="api", user=reader["pk"], expiring=True)
    if token["user"] != reader["pk"] or reader["is_superuser"]:
        raise SystemExit("Unexpected membership reader principal")
    value = sim.request("/api/v3/core/tokens/aster-reader/view_key/")["key"]
    secret("aster-authentik-demo-reader", {"authentik_read_token": value})
    Path(os.environ["ASTER_DEMO_REGISTRATION"]).write_text(json.dumps({"groups": groups, "users": users}))


if __name__ == "__main__":
    if sys.argv[1:] == ["render"]:
        render()
    else:
        k = ["kubectl", "--context", os.environ["ASTER_KUBE_CONTEXT"]]
        subprocess.run(["bash", here.parent / "guard.sh", k[-1]], check=True)
        if sys.argv[1:] == ["secrets"]:
            create_secrets()
        elif sys.argv[1:] == ["register"]:
            with subprocess.Popen(k + ["-n", identity, "port-forward", "--address", "127.0.0.1",
                                       "svc/authentik-demo-server", ":80"], stdout=subprocess.PIPE, text=True) as fwd:
                try:
                    register(int(fwd.stdout.readline().split("127.0.0.1:")[1].split()[0]))
                except Exception as error:
                    # Authentik API validation details can contain credentials.
                    raise SystemExit(f"Benchmark registration failed ({type(error).__name__})") from None
                finally:
                    fwd.terminate()
        else:
            raise SystemExit("Expected render, secrets or register")
