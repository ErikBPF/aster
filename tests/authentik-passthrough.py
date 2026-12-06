#!/usr/bin/env python3
"""Disposable Authentik -> Trino credential-passthrough gate.

Starts a private Authentik instance and a TLS Trino with JWT authentication,
obtains a real Authentik access token, then runs the ignored Rust adapter test
that sends that token through `TrinoEngine` in passthrough mode. Trino's file
access control makes the decision from the token's `sub`; the runner prints
`authentik-passthrough-validation OK` only after the positive and negative
checks pass.

No standing cluster, production issuer or committed credential is used. The
project is removed on exit; values are redacted from failure output.
"""

from __future__ import annotations

import base64
import json
import os
import pathlib
import secrets
import shutil
import socket
import ssl
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
COMPOSE = pathlib.Path(__file__).with_name("authentik-passthrough.compose.yaml")
AUTHENTIK_IMAGE = (
    "ghcr.io/goauthentik/server:2026.5.6"
    "@sha256:5a77d345a63452cda3762c573070e50a9e4be7f500fb1d82de18d95f705a898c"
)


def free_port() -> str:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return str(sock.getsockname()[1])


def write(path: pathlib.Path, content: str) -> None:
    path.write_text(content)
    path.chmod(0o600)


def redacted(output: str, values: dict[str, str]) -> str:
    for key in (
        "AUTHENTIK_DB_PASSWORD",
        "AUTHENTIK_SECRET_KEY",
        "AUTHENTIK_BOOTSTRAP_PASSWORD",
        "AUTHENTIK_BOOTSTRAP_TOKEN",
        "AUTHENTIK_CLIENT_SECRET",
        "AUTHENTIK_TOKEN",
        "AUTHENTIK_APP_PASSWORD",
    ):
        if values.get(key):
            output = output.replace(values[key], "<redacted>")
    return output


def compose(project: str, values: dict[str, str], *args: str) -> str:
    result = subprocess.run(
        ["docker", "compose", "-f", str(COMPOSE), "-p", project, *args],
        env={**os.environ, **values},
        capture_output=True,
        text=True,
    )
    if result.returncode:
        lines = [
            line
            for line in redacted(result.stdout + result.stderr, values).splitlines()
            if any(
                marker in line
                for marker in ("Error", "error", "Exception", "failed", "denied", "timeout")
            )
        ]
        raise RuntimeError(
            f"compose {args[:2]} exited {result.returncode}: " + " | ".join(lines[-10:])
        )
    return redacted(result.stdout + result.stderr, values)


def request(
    url: str,
    *,
    body: bytes | None = None,
    headers: dict[str, str] | None = None,
    context: ssl.SSLContext | None = None,
    method: str | None = None,
    timeout: int = 20,
) -> tuple[int, bytes]:
    req = urllib.request.Request(
        url, data=body, method=method, headers=headers or {}
    )
    with urllib.request.urlopen(req, context=context, timeout=timeout) as response:
        return response.status, response.read()


def json_request(
    url: str,
    token: str | None = None,
    *,
    body: dict | None = None,
    method: str | None = None,
) -> dict:
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = "Bearer " + token
    payload = None if body is None else json.dumps(body).encode()
    try:
        status, raw = request(url, headers=headers, body=payload, method=method)
    except urllib.error.HTTPError as error:
        detail = error.read().decode(errors="replace")[:1200]
        raise RuntimeError(
            f"{method or 'GET'} {url} -> HTTP {error.code}: {detail}"
        ) from error
    assert status < 300, f"{url} returned {status}"
    return json.loads(raw) if raw else {}


def wait_for(url: str, values: dict[str, str], *, headers: dict[str, str] | None = None,
             attempts: int = 120, context: ssl.SSLContext | None = None) -> None:
    last: Exception | None = None
    for _ in range(attempts):
        try:
            request(url, headers=headers, timeout=4, context=context)
            return
        except (urllib.error.URLError, TimeoutError, OSError) as error:
            last = error
            time.sleep(2)
    raise RuntimeError(f"timed out waiting for {redacted(url, values)}: {last}")


def authentik_api(base: str, token: str, path: str, *, body: dict | None = None,
                  method: str | None = None) -> dict:
    return json_request(base + "/api/v3/" + path, token, body=body, method=method)


def first(results: list[dict], marker: str) -> dict:
    assert results, f"no results for {marker}"
    return results[0]


def create_provider(base: str, token: str, values: dict[str, str]) -> tuple[str, str, str]:
    """Create an OAuth2 provider and application; return (client_id, secret)."""
    users = authentik_api(base, token, "core/users/?username=akadmin")
    admin = first(users["results"], "akadmin")
    user_pk = admin["pk"]
    subject = admin["uuid"]

    keys = authentik_api(
        base, token, "crypto/certificatekeypairs/?name=authentik%20Self-signed%20Certificate"
    )
    signing_key = first(keys["results"], "signing key")["pk"]

    for _ in range(60):
        flows = authentik_api(base, token, "flows/instances/")["results"]
        if flows:
            break
        time.sleep(2)
    else:
        raise RuntimeError("Authentik default flows did not appear")
    slugs = {flow["slug"]: flow["pk"] for flow in flows}
    auth_slug = next(
        (
            slug
            for slug in (
                "default-provider-authorization-implicit-consent",
                "default-provider-authorization-consent",
                "default-provider-authorization-explicit-consent",
            )
            if slug in slugs
        ),
        None,
    )
    if auth_slug is None:
        # A bootstrap instance may not have the default provider flows yet.
        # Create an implicit-consent flow: one consent stage that succeeds
        # without a prompt.
        stage = authentik_api(
            base,
            token,
            "stages/consent/",
            method="POST",
            body={
                "name": "aster implicit consent",
                "mode": "permanent",
                "consent_message": "Authorize Aster",
                "consent_message_implicit": "Authorize Aster",
            },
        )
        flow = authentik_api(
            base,
            token,
            "flows/instances/",
            method="POST",
            body={
                "name": "aster provider authorization",
                "slug": "aster-provider-authorization",
                "title": "Authorize Aster",
                "designation": "authorization",
                "authentication": "require_authenticated",
                "policy_engine_mode": "any",
                "compatibility_mode": False,
            },
        )
        authentik_api(
            base,
            token,
            "flows/bindings/",
            method="POST",
            body={
                "target": flow["pk"],
                "stage": stage["pk"],
                "order": 0,
                "evaluate_on_plan": True,
                "re_evaluate_policies": True,
            },
        )
        auth_slug = "aster-provider-authorization"
    auth_flow = slugs.get(auth_slug)
    if auth_flow is None:
        flows = authentik_api(base, token, "flows/instances/?slug=" + auth_slug)["results"]
        auth_flow = first(flows, auth_slug)["pk"]
    invalidation_flow = slugs.get("default-provider-invalidation-flow")
    assert invalidation_flow, f"no default invalidation flow: {sorted(slugs)}"

    mappings = authentik_api(base, token, "propertymappings/provider/scope/")
    by_scope = {item["scope_name"]: item["pk"] for item in mappings["results"]}
    groups_mapping = next(
        (item for item in mappings["results"] if item["scope_name"] == "groups"), None
    )
    if groups_mapping is None:
        created = authentik_api(
            base,
            token,
            "propertymappings/provider/scope/",
            method="POST",
            body={
                "name": "aster groups",
                "scope_name": "groups",
                "description": "Aster test group claim",
                "expression": "return {'groups': [group.name for group in request.user.groups.all()]}",
            },
        )
        groups_mapping = created
    property_mappings = [
        by_scope[scope]
        for scope in ("openid", "profile", "email")
        if scope in by_scope
    ] + [groups_mapping["pk"]]

    client_id = "aster-test"
    secret = secrets.token_urlsafe(32)
    provider = authentik_api(
        base,
        token,
        "providers/oauth2/",
        method="POST",
        body={
            "name": "aster-test",
            "authorization_flow": auth_flow,
            "invalidation_flow": invalidation_flow,
            "client_type": "confidential",
            "client_id": client_id,
            "client_secret": secret,
            "grant_types": [
                "authorization_code",
                "refresh_token",
                "client_credentials",
                "password",
            ],
            "redirect_uris": [
                {
                    "matching_mode": "strict",
                    "url": "http://127.0.0.1:8080/callback",
                }
            ],
            "signing_key": signing_key,
            "sub_mode": "user_uuid",
            "include_claims_in_id_token": True,
            "property_mappings": property_mappings,
        },
    )
    authentik_api(
        base,
        token,
        "core/applications/",
        method="POST",
        body={"name": "Aster Test", "slug": "aster-test", "provider": provider["pk"]},
    )

    # An app password for the machine token request. The bootstrap token is an
    # API token, not necessarily an OAuth app password.
    app_password_response = authentik_api(
        base,
        token,
        "core/tokens/",
        method="POST",
        body={
            "identifier": "aster-test",
            "intent": "app_password",
            "user": user_pk,
            "expiring": False,
        },
    )
    # The create serializer does not return the key. Set a known value through
    # the dedicated action, then use it for the machine token request.
    app_password = secrets.token_urlsafe(32)
    authentik_api(
        base,
        token,
        "core/tokens/aster-test/set_key/",
        method="POST",
        body={"key": app_password},
    )
    values["AUTHENTIK_APP_PASSWORD"] = app_password
    return client_id, secret, subject


def token_from_provider(base: str, client_id: str, secret: str,
                        values: dict[str, str]) -> dict:
    discovery = json_request(
        base + "/application/o/aster-test/.well-known/openid-configuration"
    )
    endpoint = discovery["token_endpoint"]
    attempts = [
        {
            "grant_type": "password",
            "client_id": client_id,
            "client_secret": secret,
            "username": "akadmin",
            "password": values["AUTHENTIK_APP_PASSWORD"],
            "scope": "openid profile email groups",
        },
        {
            "grant_type": "client_credentials",
            "client_id": client_id,
            "client_secret": secret,
            "scope": "openid profile email groups",
        },
    ]
    last: Exception | None = None
    for form in attempts:
        try:
            status, raw = request(
                endpoint,
                body=urllib.parse.urlencode(form).encode(),
                headers={"Content-Type": "application/x-www-form-urlencoded"},
            )
            assert status < 300, f"token endpoint returned {status}"
            return json.loads(raw)
        except urllib.error.HTTPError as error:
            detail = error.read().decode(errors="replace")[:500]
            last = RuntimeError(
                f"{form['grant_type']} -> HTTP {error.code}: {detail}"
            )
        except AssertionError as error:
            last = error
    raise RuntimeError(f"Authentik token request failed: {last}")


def decode_jwt(token: str) -> dict:
    payload = token.split(".")[1]
    payload += "=" * (-len(payload) % 4)
    return json.loads(base64.urlsafe_b64decode(payload))


def generate_trino_config(work: pathlib.Path, issuer: str, audience: str,
                          subject: str) -> pathlib.Path:
    config = work / "trino"
    catalog = config / "catalog"
    catalog.mkdir(parents=True)

    def openssl(*args: str) -> None:
        result = subprocess.run(["openssl", *args], capture_output=True, text=True)
        if result.returncode:
            raise RuntimeError("fixture TLS certificate generation failed")

    openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
            "-keyout", str(work / "ca.key"), "-out", str(work / "ca.crt"),
            "-subj", "/CN=Aster Authentik fixture CA",
            "-addext", "basicConstraints=critical,CA:TRUE",
            "-addext", "keyUsage=keyCertSign,cRLSign")
    openssl("req", "-new", "-newkey", "rsa:2048", "-nodes",
            "-keyout", str(work / "tls.key"), "-out", str(work / "tls.csr"),
            "-subj", "/CN=localhost")
    write(work / "tls.ext", "\n".join((
        "subjectAltName=DNS:localhost,IP:127.0.0.1",
        "basicConstraints=critical,CA:FALSE",
        "keyUsage=digitalSignature,keyEncipherment",
        "extendedKeyUsage=serverAuth",
    )) + "\n")
    openssl("x509", "-req", "-in", str(work / "tls.csr"),
            "-CA", str(work / "ca.crt"), "-CAkey", str(work / "ca.key"),
            "-CAcreateserial", "-out", str(work / "tls.crt"), "-days", "1",
            "-sha256", "-extfile", str(work / "tls.ext"))
    write(config / "tls.pem", (work / "tls.key").read_text() + (work / "tls.crt").read_text())

    # The JWKS is fetched over the compose network. The issuer is the public
    # loopback URL the browser and token use; Trino compares it as a string.
    write(config / "config.properties", "\n".join((
        "coordinator=true",
        "node-scheduler.include-coordinator=true",
        "http-server.http.port=8080",
        "http-server.https.enabled=true",
        "http-server.https.port=8443",
        "http-server.https.keystore.path=/etc/trino/tls.pem",
        "http-server.authentication.type=JWT",
        "http-server.authentication.jwt.key-file=http://authentik-server:9000/application/o/aster-test/jwks/",
        "http-server.authentication.jwt.required-issuer=" + issuer,
        "http-server.authentication.jwt.required-audience=" + audience,
        "internal-communication.shared-secret=" + secrets.token_urlsafe(48),
        "discovery.uri=https://localhost:8443",
        "catalog.management=static",
        "query.max-memory=1GB",
        "query.max-memory-per-node=512MB",
    )) + "\n")
    write(config / "node.properties", "node.environment=authentik\nnode.id=trino-1\nnode.data-dir=/data/trino\n")
    write(config / "jvm.config", "\n".join((
        "-server", "-Xmx2G", "-XX:+UseG1GC", "-XX:G1HeapRegionSize=32M",
        "-XX:+ExplicitGCInvokesConcurrent", "-XX:+HeapDumpOnOutOfMemoryError",
        "-XX:+ExitOnOutOfMemoryError", "-Djdk.attach.allowAttachSelf=true",
    )) + "\n")
    write(config / "access-control.properties",
          "access-control.name=file\nsecurity.config-file=/etc/trino/rules.json\n")
    rules = {
        "catalogs": [{"user": f"^{subject}$", "catalog": "^tpch$", "allow": "read-only"}],
        "tables": [
            {
                "user": f"^{subject}$",
                "catalog": "^tpch$",
                "schema": "^tiny$",
                "table": "^orders$",
                "privileges": ["SELECT"],
            }
        ],
    }
    write(config / "rules.json", json.dumps(rules))
    write(catalog / "tpch.properties", "connector.name=tpch\n")
    return work / "ca.crt"


def main() -> int:
    project = "aster-authentik-passthrough"
    values = {
        "AUTHENTIK_IMAGE": AUTHENTIK_IMAGE,
        "AUTHENTIK_PORT": free_port(),
        "AUTHENTIK_TRINO_PORT": free_port(),
        "AUTHENTIK_DB_PASSWORD": secrets.token_urlsafe(24),
        "AUTHENTIK_SECRET_KEY": secrets.token_urlsafe(48),
        "AUTHENTIK_BOOTSTRAP_PASSWORD": secrets.token_urlsafe(24),
        "AUTHENTIK_BOOTSTRAP_TOKEN": secrets.token_urlsafe(32),
    }
    work = pathlib.Path(tempfile.mkdtemp(prefix="aster-authentik-"))
    values["AUTHENTIK_TRINO_CONFIG_DIR"] = str(work / "trino")
    base = f"http://127.0.0.1:{values['AUTHENTIK_PORT']}"
    try:
        compose(project, values, "up", "-d", "postgres", "redis", "authentik-server", "authentik-worker")
        wait_for(base + "/-/health/ready/", values)
        wait_for(
            base + "/api/v3/root/config/",
            values,
            headers={"Authorization": "Bearer " + values["AUTHENTIK_BOOTSTRAP_TOKEN"]},
        )
        client_id, secret, subject = create_provider(
            base, values["AUTHENTIK_BOOTSTRAP_TOKEN"], values
        )
        values["AUTHENTIK_CLIENT_SECRET"] = secret
        token_response = token_from_provider(base, client_id, secret, values)
        access_token = token_response["access_token"]
        values["AUTHENTIK_TOKEN"] = access_token
        claims = decode_jwt(access_token)
        assert claims["sub"] == subject, "token subject did not match the admin UUID"
        issuer = claims["iss"]
        audience = claims["aud"] if isinstance(claims["aud"], str) else claims["aud"][0]
        print(f"authentik token: iss={issuer} sub={subject}", flush=True)

        generate_trino_config(work, issuer, audience, subject)
        compose(project, values, "up", "-d", "trino")
        trino_url = f"https://127.0.0.1:{values['AUTHENTIK_TRINO_PORT']}/v1/info"
        wait_for(
            trino_url,
            values,
            # Trino's TLS is private to this fixture; skip verification only for
            # the readiness probe, the Rust test pins the CA.
            attempts=90,
            context=ssl._create_unverified_context(),
        )
        for _ in range(60):
            try:
                _, raw = request(
                    trino_url,
                    context=ssl._create_unverified_context(),
                    timeout=4,
                )
                if b'"starting":false' in raw or b'"starting": false' in raw:
                    break
            except (urllib.error.URLError, TimeoutError, OSError):
                pass
            time.sleep(2)
        else:
            raise RuntimeError("Trino did not leave the starting state")

        env = {
            **os.environ,
            "RUSTC_WRAPPER": "",
            "ASTER_AUTHENTIK_TRINO_ENDPOINT": f"https://127.0.0.1:{values['AUTHENTIK_TRINO_PORT']}",
            "ASTER_AUTHENTIK_TRINO_CA_FILE": str(work / "ca.crt"),
            "ASTER_AUTHENTIK_TOKEN": access_token,
            "ASTER_AUTHENTIK_SUBJECT": subject,
        }
        result = subprocess.run(
            [
                "devenv",
                "shell",
                "--",
                "cargo",
                "test",
                "-p",
                "aster-engines",
                "--test",
                "trino_passthrough",
                "authentik_access_token_reaches_trino_policy",
                "--",
                "--ignored",
                "--exact",
                "--nocapture",
            ],
            cwd=ROOT,
            env=env,
            capture_output=True,
            text=True,
        )
        output = redacted(result.stdout + result.stderr, values)
        if result.returncode:
            raise RuntimeError("Rust passthrough test failed:\n" + output)
        print(output.strip().splitlines()[-1] if output.strip() else "", flush=True)
        print("authentik-passthrough-validation OK", flush=True)
        return 0
    finally:
        try:
            compose(project, values, "down", "-v")
        except RuntimeError as error:
            print(f"cleanup also failed: {error}", file=sys.stderr)
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as error:  # noqa: BLE001 - the runner reports its own failure
        print(f"authentik-passthrough-validation FAILED: {error}", file=sys.stderr)
        raise SystemExit(1)
