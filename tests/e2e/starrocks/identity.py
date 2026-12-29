"""Separate the shared Aster editor grant from per-user Polaris privileges."""
import base64
import importlib.util
import json
import runpy
import secrets
import subprocess
import sys
import urllib.error
import uuid


CATALOG = "quickstart_catalog"
NAMESPACE = {"type": "namespace", "namespace": ["sales"]}
BROWSE = dict(NAMESPACE, privilege="NAMESPACE_READ_PROPERTIES")
# Iceberg bootstrap checks CATALOG_READ_CONFIG at the catalog root.
CONFIG = {"type": "catalog", "privilege": "CATALOG_READ_CONFIG"}
GRANTS = {
    "alice": ("sales_reader", [CONFIG, BROWSE, dict(NAMESPACE, privilege="TABLE_READ_DATA")]),
    "bob": ("orders_browser", [CONFIG, BROWSE, dict(NAMESPACE, type="table", tableName="orders",
                                            privilege="TABLE_READ_PROPERTIES")]),
}


def render(source):
    prefix = "    polaris.oidc.principal-roles-mapper."
    old = """filter=^aster-editors$
mappings[0].regex=^aster-editors$
mappings[0].replacement=PRINCIPAL_ROLE:service_admin"""
    new = """filter=^aster-(sales-readers|orders-browsers)$
mappings[0].regex=^aster-sales-readers$
mappings[0].replacement=PRINCIPAL_ROLE:sales_reader
mappings[1].regex=^aster-orders-browsers$
mappings[1].replacement=PRINCIPAL_ROLE:orders_browser"""

    def block(lines):
        return "\n".join(prefix + line for line in lines.splitlines())

    if source.count(block(old)) != 1:
        raise ValueError("unexpected Polaris principal role mapping")
    # The simulation repeatedly grants its demo user service_admin. Keep both test users separate.
    return source.replace(block(old), block(new)).replace("alice", "svc-aster-polaris-seed")


def provision_polaris(call, revoke):
    if revoke:
        call("DELETE", f"principal-roles/orders_browser/catalog-roles/{CATALOG}/orders_browser")
        return

    # Polaris 1.9 container TABLE_LIST exposes every child. Instead, let the
    # list endpoint filter individual tables by TABLE_READ_PROPERTIES.
    catalog = f"catalogs/{CATALOG}"
    config = call("GET", catalog)
    filtering = "polaris.config.enable-entity-level-list-filtering"
    if config["properties"].get(filtering) != "true":
        call("PUT", catalog, {"currentEntityVersion": config["entityVersion"],
                              "properties": {**config["properties"], filtering: "true"}})
        if call("GET", catalog)["properties"].get(filtering) != "true":
            raise RuntimeError("Polaris did not enable per-table filtering")
    for user, (role, privileges) in GRANTS.items():
        principal = {"principalRole": {"name": role}}
        local = {"catalogRole": {"name": role}}
        call("POST", "principals", {"principal": {"name": user}})
        call("POST", "principal-roles", principal)
        call("POST", f"{catalog}/catalog-roles", local)
        for privilege in privileges:
            call("PUT", f"{catalog}/catalog-roles/{role}/grants", privilege)
        call("PUT", f"principal-roles/{role}/catalog-roles/{CATALOG}", local)
        call("PUT", f"principals/{user}/principal-roles", principal)


def polaris(kube, base, revoke):
    client = runpy.run_path("tests/polaris-delta-live.py")
    setup = json.loads(subprocess.check_output([*kube, "-n", "polaris", "get", "deploy/polaris-setup", "-o", "json"]))
    env = {v["name"]: v["value"] for v in setup["spec"]["template"]["spec"]["containers"][0]["env"]}
    token = client["token"](base, {"V9C_POLARIS_SECRET": env["CLIENT_SECRET"]})

    def call(method, path, body=None):
        try:
            return client["api"](base, "/api/management/v1/" + path, method=method, body=body, token=token)
        except urllib.error.HTTPError as error:
            if (method, error.code) not in (("POST", 409), ("DELETE", 404)):
                raise SystemExit(f"Polaris {method} {path} failed ({error.code})") from None

    provision_polaris(call, revoke)


def authentik(kube, base):
    spec = importlib.util.spec_from_file_location("sim", "tests/authentik-sim-setup.py")
    sim = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(sim)
    sim.BASE = base
    stored = subprocess.check_output([*kube, "-n", "authentik", "get", "secret", "authentik-env",
                                      "-o", "jsonpath={.data.AUTHENTIK_BOOTSTRAP_TOKEN}"])
    sim.TOKEN = base64.b64decode(stored).decode()

    def group(name):
        path = "/api/v3/core/groups/"
        existing = sim.find(path, name=name)
        return (existing or sim.request(path, method="POST", body={"name": name}))["pk"]

    password = secrets.token_hex(24)
    grants = []
    users = "/api/v3/core/users/"
    for name, tenant in (("alice", "aster-sales-readers"), ("bob", "aster-orders-browsers")):
        groups = [group("aster-editors"), group(tenant)]
        user = sim.find(users, username=name)
        if user:
            sim.request(f"{users}{user['pk']}/", method="PATCH", body={"groups": groups})
        elif name == "bob":
            user = sim.request(users, method="POST", body={"username": name, "name": "Bob Simulation",
                                                          "email": "bob@example.invalid", "groups": groups})
        else:
            raise SystemExit("Run sim-setup before StarRocks identity setup")
        if name == "bob":
            sim.request(f"{users}{user['pk']}/set_password/", method="POST", body={"password": password})
        grants.extend([f"{name}:starrocks", f"{uuid.UUID(user['uuid'])}:starrocks"])
    secret = {"apiVersion": "v1", "kind": "Secret", "metadata": {"name": "aster-e2e-bob"},
              "stringData": {"password": password}}
    subprocess.run([*kube, "-n", "aster", "apply", "--server-side", "-f", "-"],
                   input=json.dumps(secret).encode(), stderr=subprocess.DEVNULL, check=True)
    subprocess.run([*kube, "-n", "aster", "set", "env", "deployment/aster-server",
                    "ASTER_GRANTS=" + ",".join(grants)], check=True)
    subprocess.run([*kube, "-n", "aster", "rollout", "status", "deployment/aster-server",
                    "--timeout=300s"], check=True)


def main(args):
    if args == ["render"]:
        sys.stdout.write(render(sys.stdin.read()))
        return
    if not args or args[1:] not in ([], ["revoke"]):
        raise SystemExit("expected a disposable cluster name and optional revoke")
    subprocess.run(["bash", "tests/e2e/guard.sh", args[0]], check=True)
    kube = ["kubectl", "--context", args[0]]
    forward = runpy.run_path("tests/e2e/catalog/probe.py")["forward"]
    revoke = len(args) == 2
    with forward(kube, "polaris", "polaris", 8181) as endpoint:
        polaris(kube, endpoint, revoke)
    if not revoke:
        with forward(kube, "authentik", "authentik-server", 19000) as endpoint:
            try:
                authentik(kube, endpoint)
            except Exception as error:
                if isinstance(error.__cause__, urllib.error.HTTPError):
                    raise SystemExit(f"Authentik setup failed (HTTP {error.__cause__.code})") from None
                # Authentik validation responses can include credentials.
                raise SystemExit(f"Authentik setup failed ({type(error).__name__})") from None


if __name__ == "__main__":
    main(sys.argv[1:])
