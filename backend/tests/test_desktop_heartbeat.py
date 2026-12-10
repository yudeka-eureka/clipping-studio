"""Heartbeat aplikasi desktop: hanya data non-sensitif, dan akun hanya tertaut lewat token yang cocok."""
from __future__ import annotations

import uuid

import pytest
from fastapi.testclient import TestClient

from app import db, main
from app.main import app
from app.models import Base


@pytest.fixture(autouse=True)
def init_database():
    db.init_db()
    main.heartbeat_rate_limiter.clear()
    yield
    main.heartbeat_rate_limiter.clear()


def _row(install_id: str) -> dict | None:
    conn = db.get_connection()
    try:
        with conn.cursor() as cur:
            cur.execute("SELECT * FROM desktop_installs WHERE install_id = %s", (install_id,))
            return cur.fetchone()
    finally:
        conn.close()


def _payload(**over) -> dict:
    body = {"install_id": str(uuid.uuid4()), "app_version": "0.1.0", "os": "linux", "arch": "x86_64"}
    body.update(over)
    return body


def _register(client: TestClient) -> tuple[int, str]:
    name = f"hb_{uuid.uuid4().hex[:8]}"
    res = client.post("/api/auth/register", json={
        "username": name, "email": f"{name}@example.com", "password": "secretpassword123",
    })
    assert res.status_code == 200, res.text
    data = res.json()
    return int(data["user"]["id"]), data["token"]


def test_model_is_declared():
    table = Base.metadata.tables["desktop_installs"]
    assert {"install_id", "app_version", "os", "arch", "user_id", "pings", "first_seen", "last_seen"} <= set(table.columns.keys())


def test_records_and_updates_an_install():
    client = TestClient(app)
    body = _payload()
    res = client.post("/api/telemetry/desktop-heartbeat", json=body)
    assert res.status_code == 200, res.text
    assert res.json() == {"ok": True, "linked": False}
    row = _row(body["install_id"])
    assert row["os"] == "linux" and row["arch"] == "x86_64" and row["pings"] == 1
    assert row["user_id"] is None

    res = client.post("/api/telemetry/desktop-heartbeat", json={**body, "app_version": "0.2.0"})
    assert res.status_code == 200
    row = _row(body["install_id"])
    assert row["app_version"] == "0.2.0" and row["pings"] == 2

    counts = db.desktop_install_counts()
    assert counts["total"] >= 1 and counts["active"] >= 1


def test_links_only_the_signed_in_user():
    anon = TestClient(app)
    user_id, token = _register(TestClient(app))

    spoof = _payload(user_id=user_id)
    res = anon.post("/api/telemetry/desktop-heartbeat", json=spoof)
    assert res.status_code == 200
    assert res.json()["linked"] is False
    assert _row(spoof["install_id"])["user_id"] is None

    other_id, other_token = _register(TestClient(app))
    res = TestClient(app).post("/api/telemetry/desktop-heartbeat", json=_payload(user_id=user_id),
                               headers={"Authorization": f"Bearer {other_token}"})
    assert res.json()["linked"] is False

    mine = _payload(user_id=user_id)
    res = TestClient(app).post("/api/telemetry/desktop-heartbeat", json=mine,
                               headers={"Authorization": f"Bearer {token}"})
    assert res.json()["linked"] is True
    assert _row(mine["install_id"])["user_id"] == user_id

    # A later ping without an account keeps the link.
    res = TestClient(app).post("/api/telemetry/desktop-heartbeat", json={**mine, "user_id": None})
    assert res.status_code == 200
    assert _row(mine["install_id"])["user_id"] == user_id
    assert other_id != user_id


@pytest.mark.parametrize("bad", [
    {"install_id": "not-a-uuid"},
    {"app_version": "1.0"},
    {"app_version": "1.0.0; DROP TABLE users"},
    {"os": "android"},
    {"arch": "riscv64"},
])
def test_rejects_invalid_values(bad):
    res = TestClient(app).post("/api/telemetry/desktop-heartbeat", json=_payload(**bad))
    assert res.status_code == 422


@pytest.mark.parametrize("extra", ["video_title", "file_path", "transcript", "media_url", "api_key"])
def test_rejects_any_extra_field(extra):
    body = _payload(**{extra: "secret"})
    res = TestClient(app).post("/api/telemetry/desktop-heartbeat", json=body)
    assert res.status_code == 422
    assert _row(body["install_id"]) is None


def test_floods_are_limited_per_ip(monkeypatch):
    monkeypatch.setattr(main, "heartbeat_rate_limiter", main.ratelimit.JobRateLimiter(2, 3600))
    client = TestClient(app)
    codes = [client.post("/api/telemetry/desktop-heartbeat", json=_payload()).status_code for _ in range(3)]
    assert codes == [200, 200, 429]
