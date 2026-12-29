"""Check the disposable bundle offline, including a replaced object."""
from hashlib import sha256
import json
from pathlib import Path
import tempfile

from contracts import publish


if not __debug__:
    raise SystemExit("Require Python assertions")
with tempfile.TemporaryDirectory() as temp:
    folder = Path(temp) / "bundle"
    try:
        publish(folder, lambda key, content: content.replace(b"custkey", b"changed"))
    except ValueError as error:
        assert "digest" in str(error)
    else:
        raise AssertionError("accepted contract bytes changed in storage")
    assert not folder.exists()
    stored = {}

    def exchange(key, content):
        stored[key] = content
        return stored[key]

    receipt = publish(folder, exchange)
    data = (folder / receipt["path"]).read_bytes()
    assert stored == {receipt["uri"]: data}
    assert sha256(data).hexdigest() == receipt["sha256"]
    manifest = (folder / "manifest.json").read_bytes()
    assert sha256(manifest).hexdigest() == receipt["manifestSha256"]
    bindings = (folder / "bindings.json").read_bytes()
    assert sha256(bindings).hexdigest() == json.loads(manifest)["bindingsSha256"]
    assert json.loads(manifest)["documents"] == [
        dict(path=receipt["path"], id="aster-sales", version="1.0.0", target="polaris", sha256=receipt["sha256"])]
    document = json.loads(data)
    assert document["apiVersion"] == "v3.2.0"
    assert document["schema"][1]["description"] == "HIDDEN_CUSTOMER_METADATA"
    for index, table in enumerate(("orders", "customer")):
        assert document["schema"][index]["physicalName"] == table
        assert json.loads(bindings)["bindings"][index] == dict(
            path=receipt["path"], object=f"/schema/{index}", catalog="polaris",
            namespaceSegments=["sales"], physicalName=table)
print("STARROCKS_CONTRACT_CHECK_OK")
