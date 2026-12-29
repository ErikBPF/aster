"""Stage a synthetic ODCS document through private object storage for a disposable test."""
from hashlib import sha256
import json
from pathlib import Path
import runpy
import subprocess
import sys


def table(name, key, description):
    return {"name": name, "physicalName": name, "description": description,
            "properties": [{"name": key, "physicalName": key, "logicalType": "integer", "physicalType": "bigint"}]}


def publish(folder, exchange):
    contract = {"apiVersion": "v3.2.0", "kind": "DataContract", "id": "aster-sales", "version": "1.0.0",
                "name": "Sales", "domain": "sales", "status": "draft",
                "description": {"purpose": "Synthetic sales for StarRocks"},
                "schema": [table("orders", "orderkey", "VISIBLE_ORDER_METADATA"),
                           table("customer", "custkey", "HIDDEN_CUSTOMER_METADATA")]}
    seed = json.dumps(contract).encode()
    path = "compiled/sales.yaml"
    digest = sha256(seed).hexdigest()
    uri = f"s3://aster-odcs/{digest}/{path}"
    downloaded = exchange(uri, seed)
    if sha256(downloaded).hexdigest() != digest:
        raise ValueError("object digest differs from the pinned document")
    bindings = json.dumps({"formatVersion": 1, "version": "1", "bindings": [
        {"path": path, "object": f"/schema/{index}", "catalog": "polaris", "namespaceSegments": ["sales"],
         "physicalName": obj["physicalName"]} for index, obj in enumerate(contract["schema"])]}).encode()
    manifest = json.dumps({"manifestVersion": 1, "bundle": "aster-sales", "version": contract["version"],
                           "bindingsSha256": sha256(bindings).hexdigest(), "documents": [
                               {"path": path, "id": contract["id"], "version": contract["version"],
                                "target": "polaris", "sha256": digest}]}).encode()
    folder.mkdir(mode=0o700)
    (folder / "compiled").mkdir()
    (folder / path).write_bytes(downloaded)
    (folder / "bindings.json").write_bytes(bindings)
    (folder / "manifest.json").write_bytes(manifest)
    return dict(uri=uri, path=path, sha256=digest, version=contract["version"],
                manifestSha256=sha256(manifest).hexdigest())


def main(context, folder):
    subprocess.run(["bash", "tests/e2e/guard.sh", context], check=True)
    kube = ["kubectl", "--context", context]
    deployment = json.loads(subprocess.check_output([*kube, "-n", "polaris", "get", "deployment/rustfs", "-o", "json"]))
    env = {var["name"]: var.get("value") for var in deployment["spec"]["template"]["spec"]["containers"][0]["env"]}
    # Keep the disposable seed credential off argv and out of Aster's bundle.
    credentials = env["RUSTFS_ACCESS_KEY"] + ":" + env["RUSTFS_SECRET_KEY"]
    config = ("user = " + json.dumps(credentials) + "\n").encode()
    curl = ["curl", "--disable", "--silent", "--show-error", "--noproxy", "*", "--max-time", "30"]
    forward = runpy.run_path("tests/e2e/catalog/probe.py")["forward"]
    with forward(kube, "polaris", "rustfs", 9000) as endpoint:
        def signed(url, *args):
            return subprocess.check_output([*curl, "--fail", "--config", "-", "--aws-sigv4", "aws:amz:us-west-2:s3",
                                            *args, url], input=config)

        def exchange(uri, content):
            url = endpoint + "/" + uri.removeprefix("s3://")
            signed(endpoint + "/aster-odcs", "--request", "PUT")
            signed(url, "--request", "PUT", "--data-binary", content)
            status = subprocess.check_output([*curl, "-o", "/dev/null", "-w", "%{http_code}", url])
            if status not in (b"401", b"403"):
                raise RuntimeError("anonymous contract read did not return an access denial")
            return signed(url)

        print(json.dumps(publish(folder, exchange)))


if __name__ == "__main__":
    main(sys.argv[1], Path(sys.argv[2]))
