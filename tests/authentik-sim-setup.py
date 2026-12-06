#!/usr/bin/env python3
"""Create the simulation's Authentik user, group, provider and application.

Runs against an already-running Authentik (the sim stack's server port-forward).
Reads AUTHENTIK_BOOTSTRAP_TOKEN from the environment; never prints secrets.
Prints the user UUID used by the Aster grant.
"""

from __future__ import annotations

import json
import os
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

BASE = os.environ.get("AUTHENTIK_URL", "http://127-0-0-1.sslip.io:19000").rstrip("/")
TOKEN = os.environ.get("AUTHENTIK_BOOTSTRAP_TOKEN", "")
CLIENT_ID = "aster"
CLIENT_SECRET = os.environ.get("ASTER_OIDC_CLIENT_SECRET", "sim-aster-oidc-secret")
REDIRECTS = ["http://127.0.0.1:8080/callback"]
USERNAME = "alice"
PASSWORD = "sim-alice-password"


def request(path: str, *, method: str = "GET", body: dict | None = None) -> dict:
    headers = {"Authorization": "Bearer " + TOKEN, "Content-Type": "application/json"}
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(
        BASE + path, data=data, method=method, headers=headers
    )
    try:
        with urllib.request.urlopen(req, timeout=20) as response:
            raw = response.read()
            return json.loads(raw) if raw else {}
    except urllib.error.HTTPError as error:
        detail = error.read().decode(errors="replace")[:800]
        raise RuntimeError(f"{method} {path} -> HTTP {error.code}: {detail}") from error


def wait() -> None:
    for _ in range(120):
        try:
            request("/api/v3/root/config/")
            return
        except Exception:
            time.sleep(2)
    raise SystemExit("Authentik did not become ready")


def find(path: str, **params: str) -> dict | None:
    query = urllib.parse.urlencode(params)
    result = request(f"{path}?{query}")
    return result["results"][0] if result.get("results") else None


def mapping(scope: str, expression: str) -> str:
    existing = find(
        "/api/v3/propertymappings/provider/scope/",
        scope_name=scope,
    )
    if existing:
        return existing["pk"]
    created = request(
        "/api/v3/propertymappings/provider/scope/",
        method="POST",
        body={
            "name": f"aster {scope}",
            "scope_name": scope,
            "description": f"Aster simulation {scope} claim",
            "expression": expression,
        },
    )
    return created["pk"]


def auth_flow() -> str:
    flow = find(
        "/api/v3/flows/instances/",
        slug="default-provider-authorization-implicit-consent",
    )
    if flow:
        return flow["pk"]
    flow = find("/api/v3/flows/instances/", slug="aster-provider-authorization")
    if flow:
        return flow["pk"]
    stage = request(
        "/api/v3/stages/consent/",
        method="POST",
        body={
            "name": "aster consent",
            "mode": "permanent",
            "consent_message": "Authorize Aster",
            "consent_message_implicit": "Authorize Aster",
        },
    )
    flow = request(
        "/api/v3/flows/instances/",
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
    request(
        "/api/v3/flows/bindings/",
        method="POST",
        body={
            "target": flow["pk"],
            "stage": stage["pk"],
            "order": 0,
            "evaluate_on_plan": True,
            "re_evaluate_policies": True,
        },
    )
    return flow["pk"]


def invalidation_flow() -> str:
    flow = find(
        "/api/v3/flows/instances/", slug="default-provider-invalidation-flow"
    )
    if not flow:
        raise SystemExit("Authentik has no default invalidation flow")
    return flow["pk"]


def signing_key() -> str:
    key = find(
        "/api/v3/crypto/certificatekeypairs/",
        name="authentik Self-signed Certificate",
    )
    if not key:
        raise SystemExit("Authentik has no default signing key")
    return key["pk"]


def upsert_provider(property_mappings: list[str]) -> str:
    existing = find("/api/v3/providers/oauth2/", client_id=CLIENT_ID)
    body = {
        "name": "aster",
        "authorization_flow": auth_flow(),
        "invalidation_flow": invalidation_flow(),
        "client_type": "confidential",
        "client_id": CLIENT_ID,
        "client_secret": CLIENT_SECRET,
        "grant_types": ["authorization_code", "refresh_token", "password"],
        "redirect_uris": [
            {"matching_mode": "strict", "url": url} for url in REDIRECTS
        ],
        "signing_key": signing_key(),
        "sub_mode": "user_uuid",
        "include_claims_in_id_token": True,
        "property_mappings": property_mappings,
    }
    if existing:
        request(
            f"/api/v3/providers/oauth2/{existing['pk']}/",
            method="PATCH",
            body=body,
        )
        return existing["pk"]
    return request("/api/v3/providers/oauth2/", method="POST", body=body)["pk"]


def upsert_application(provider: str) -> None:
    existing = find("/api/v3/core/applications/", slug="aster")
    body = {"name": "Aster", "slug": "aster", "provider": provider}
    if existing:
        request(
            f"/api/v3/core/applications/{existing['slug']}/",
            method="PATCH",
            body=body,
        )
    else:
        request("/api/v3/core/applications/", method="POST", body=body)


def main() -> int:
    if not TOKEN:
        raise SystemExit("AUTHENTIK_BOOTSTRAP_TOKEN is not set")
    wait()
    group = find("/api/v3/core/groups/", name="aster-editors")
    if group is None:
        group = request(
            "/api/v3/core/groups/",
            method="POST",
            body={"name": "aster-editors"},
        )
    user = find("/api/v3/core/users/", username=USERNAME)
    if user is None:
        user = request(
            "/api/v3/core/users/",
            method="POST",
            body={
                "username": USERNAME,
                "name": "Alice Simulation",
                "email": "alice@example.invalid",
                "is_active": True,
                "groups": [group["pk"]],
            },
        )
        request(
            f"/api/v3/core/users/{user['pk']}/set_password/",
            method="POST",
            body={"password": PASSWORD},
        )
    mappings = [
        mapping("openid", "return {}"),
        mapping(
            "profile",
            "return {'preferred_username': request.user.username, "
            "'name': request.user.name, "
            "'groups': [group.name for group in request.user.groups.all()]}",
        ),
        mapping("email", "return {'email': request.user.email}"),
        mapping(
            "groups",
            "return {'groups': [group.name for group in request.user.groups.all()]}",
        ),
    ]
    provider = upsert_provider(mappings)
    upsert_application(provider)
    print(f"AUTHENTIK_ALICE_UUID={user['uuid']}")
    print(f"AUTHENTIK_USER={USERNAME}")
    print(f"AUTHENTIK_ISSUER={BASE}/application/o/{CLIENT_ID}/")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as error:  # noqa: BLE001
        print(f"authentik-sim-setup failed: {error}", file=sys.stderr)
        raise SystemExit(1)
