"""Check role separation without any cluster clients."""
from pathlib import Path
import runpy
import subprocess
import sys

import yaml

source = Path("examples/starrocks-authentik-polaris/k8s/polaris.yaml").read_text()


def check(text):
    assert "/principals/alice/principal-roles" not in text, "setup continually grants Alice admin"
    config = next(doc for doc in yaml.safe_load_all(text) if doc["metadata"]["name"] == "polaris-config")
    props = config["data"]["application.properties"]
    assert "aster-editors" not in props, "compute group implies Polaris admin"
    assert "mappings[0].regex=^aster-sales-readers$" in props
    assert "mappings[1].regex=^aster-orders-browsers$" in props
    assert "mappings[1].replacement=PRINCIPAL_ROLE:orders_browser" in props


def check_policy(provision):
    calls = []
    catalog = {"entityVersion": 23, "properties": {"default-base-location": "s3://fixture/"}}

    def call(method, path, body=None):
        calls.append((method, path, body))
        if path == "catalogs/quickstart_catalog":
            if method == "PUT":
                assert body["currentEntityVersion"] == 23
                catalog["properties"] = body["properties"]
            return catalog

    provision(call, False)
    assert catalog["properties"] == {"default-base-location": "s3://fixture/",
                                     "polaris.config.enable-entity-level-list-filtering": "true"}
    grants = [body for method, path, body in calls if path.endswith("/orders_browser/grants")]
    assert grants == [
        {"type": "catalog", "privilege": "CATALOG_READ_CONFIG"},
        {"type": "namespace", "namespace": ["sales"], "privilege": "NAMESPACE_READ_PROPERTIES"},
        {"type": "table", "namespace": ["sales"], "tableName": "orders", "privilege": "TABLE_READ_PROPERTIES"},
    ]
    assert ("PUT", "principals/bob/principal-roles", {"principalRole": {"name": "orders_browser"}}) in calls
    calls.clear()
    provision(call, True)
    assert calls == [("DELETE", "principal-roles/orders_browser/catalog-roles/quickstart_catalog/orders_browser", None)]


if __name__ == "__main__":
    script = Path(__file__).with_name("identity.py")
    check(subprocess.check_output([sys.executable, script, "render"], text=True, input=source))
    check_policy(runpy.run_path(script)["provision_polaris"])
    refused = subprocess.run([sys.executable, script, "aster", "revoke"], capture_output=True)
    assert refused.returncode and b"disposable" in refused.stderr

    init = Path("examples/starrocks-authentik-polaris/k8s/catalog-init.yaml").read_text()
    assert '"iceberg.catalog.vended-credentials-enabled"="true"' in init, "missing delegated storage credentials"
    assert '"aws.s3.access_key"=' not in init and '"aws.s3.secret_key"=' not in init
    print("STARROCKS_IDENTITY_OK")
