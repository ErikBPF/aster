"""Run only inside the isolated sim-ai network. Never send model SQL to the engine."""
import json
import re
import socket
import time
from urllib.request import Request, urlopen


def post(path, body):
    request = Request("http://127.0.0.1:8080/" + path, json.dumps(body).encode(), {
        "Content-Type": "application/json",
        "Cookie": "aster_subject=alice; aster_roles=admin",
    })
    with urlopen(request, timeout=90) as response:
        return json.load(response)


for _ in range(30):
    try:
        with socket.create_connection(("127.0.0.1", 8080), timeout=1):
            break
    except OSError:
        time.sleep(1)

rpc = "aster.v1.Aster/"
policy = post(rpc + "GetPersonalModelPolicy", {})
post(rpc + "PutPersonalModelPolicy", {
    "expectedRevision": policy.get("revision", "0"), "subjects": ["alice"],
})
post(rpc + "PutPersonalModel", {
    "id": "local", "baseUrl": "http://127.0.0.1:7778/v1",
    "model": "qwen2.5-coder:0.5b", "token": "",
})
draft = post("api/ai", {
    "helper": "personal/local",
    "target": {"engine": "starrocks", "catalogContext": "polaris", "schema": "sales"},
    "prompt": "Write a single SELECT to count all rows in polaris.sales.orders using COUNT(*).",
})["sql"]
count = (r"select\s+count\s*\(\s*\*\s*\)(?:\s+(?:as\s+)?[a-z_]\w*)?"
         r"\s+from\s+polaris\.sales\.orders\s*;?")
if not re.fullmatch(count, draft.replace("`", "").strip(), re.IGNORECASE):
    raise SystemExit("Expected a COUNT(*) draft for polaris.sales.orders")
print("Local AI draft OK (review only, no SQL executed)")
