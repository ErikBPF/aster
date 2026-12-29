"""Render the disposable identity simulation with caller-scoped Polaris and pinned ODCS."""
import json
from pathlib import Path
import re
import sys

import yaml


receipt = json.loads(Path(sys.argv[1]).read_text())
if receipt["path"] != "compiled/sales.yaml" or not re.fullmatch("[a-f0-9]{64}", receipt["manifestSha256"]):
    raise SystemExit("Unexpected StarRocks ODCS receipt")
source = Path("examples/starrocks-authentik-polaris/k8s/aster.yaml")
resources = list(yaml.safe_load_all(source.read_text()))
deployment = next(r for r in resources if r["kind"] == "Deployment" and r["metadata"]["name"] == "aster-server")
pod = deployment["spec"]["template"]["spec"]
server = next(c for c in pod["containers"] if c["name"] == "server")
env = {e["name"]: e for e in server["env"]}
if env["ASTER_SIM_MODE"]["value"] != "1" or env["ASTER_ALLOW_PROTECTED_METADATA"]["value"] != "1":
    raise SystemExit("Expected the simulation metadata configuration")
if env["ASTER_CATALOG_BINDINGS"]["value"] != "polaris;starrocks;polaris;protected":
    raise SystemExit("Expected protected StarRocks execution")
# Retain the simulation endpoint and warehouse, dropping both server credential slots.
catalog = env["ASTER_CATALOGS"]["value"].split(";")
if catalog[:2] != ["polaris", "polaris"] or len(catalog) != 6:
    raise SystemExit("Unexpected simulation catalog")
env["ASTER_CATALOGS"]["value"] = ";".join(catalog[:4]) + ";;;protected"
root = "/etc/aster/odcs"
server["env"].extend([
    {"name": "ASTER_CONTRACT_BUNDLE", "value": root},
    {"name": "ASTER_CONTRACT_MANIFEST_SHA256", "value": receipt["manifestSha256"]},
    {"name": "ASTER_CONTRACT_BUNDLE_VERSION", "value": receipt["version"]},
])
pod["volumes"].append({"name": "odcs", "configMap": {"name": "aster-odcs"}})
for path in ("manifest.json", "bindings.json", receipt["path"]):
    server["volumeMounts"].append({"name": "odcs", "readOnly": True,
                                  "mountPath": f"{root}/{path}", "subPath": Path(path).name})
yaml.safe_dump_all(resources, sys.stdout, sort_keys=False)
