import asyncio
import json
from pathlib import Path
from unittest.mock import AsyncMock, patch

import pytest
from fastapi.testclient import TestClient

from app import main, pipeline
from app.jobs import Store, store


def _write_job(jobs_dir: Path, job: dict) -> Path:
    jdir = jobs_dir / job["id"]
    (jdir / "clips").mkdir(parents=True, exist_ok=True)
    (jdir / "job.json").write_text(json.dumps(job), encoding="utf-8")
    return jdir


def test_infer_resume_stage_detects_disk_progress(tmp_path, monkeypatch):
    jobs_dir = tmp_path / "jobs"
    monkeypatch.setattr(store, "DATA_DIR", jobs_dir)

    job_dl = {"id": "job-dl", "source_type": "url", "name": "https://youtu.be/abc", "clips": []}
    _write_job(jobs_dir, job_dl)
    assert pipeline.infer_resume_stage(job_dl) == "download"

    job_an = {
        "id": "job-an",
        "source_type": "url",
        "name": "Video",
        "source": "source.mp4",
        "meta": {"duration": 60.0, "width": 1920, "height": 1080, "fps": 30.0, "has_audio": True},
        "clips": [],
    }
    jdir_an = _write_job(jobs_dir, job_an)
    (jdir_an / "source.mp4").write_bytes(b"video-bytes")
    assert pipeline.infer_resume_stage(job_an) == "analyze"

    job_ren = {
        **job_an,
        "id": "job-ren",
        "clips": [{"id": "c1", "status": "queued", "file": None}],
    }
    jdir_ren = _write_job(jobs_dir, job_ren)
    (jdir_ren / "source.mp4").write_bytes(b"video-bytes")
    assert pipeline.infer_resume_stage(job_ren) == "render"


def test_store_and_startup_recovery_resumes_from_completed_stage(tmp_path, monkeypatch):
    async def _test():
        jobs_dir = tmp_path / "jobs"
        monkeypatch.setattr("app.jobs.DATA_DIR", jobs_dir)
        monkeypatch.setattr(Store, "DATA_DIR", jobs_dir)

        # 1. Interrupted during rendering (source + clips already exist -> should auto-resume render)
        j1 = {
            "id": "job-interrupted-render",
            "name": "Render Job",
            "source_type": "upload",
            "created_at": 1000.0,
            "status": "rendering",
            "stage": "Merender klip…",
            "progress": 0.5,
            "error": None,
            "source": "source.mp4",
            "meta": {"duration": 30.0, "width": 1080, "height": 1920, "fps": 30.0, "has_audio": True},
            "clips": [{"id": "c1", "status": "rendering", "progress": 0.4, "error": None, "file": None}],
            "logs": [],
            "options": {"aspect": "9:16", "layout": "face"},
        }
        d1 = _write_job(jobs_dir, j1)
        (d1 / "source.mp4").write_bytes(b"video")

        # 2. Interrupted during analyzing in PUBLIC_MODE without stored key -> needs manual Retry
        j2 = {
            "id": "job-interrupted-analyze-nokey",
            "name": "Analyze Job",
            "source_type": "url",
            "created_at": 1001.0,
            "status": "analyzing",
            "stage": "Menganalisis...",
            "progress": 0.3,
            "error": None,
            "source": "source.mp4",
            "meta": {"duration": 30.0, "width": 1080, "height": 1920, "fps": 30.0, "has_audio": True},
            "clips": [],
            "logs": [],
            "options": {"aspect": "9:16", "layout": "face"},
        }
        d2 = _write_job(jobs_dir, j2)
        (d2 / "source.mp4").write_bytes(b"video")

        fresh_store = Store()
        assert set(fresh_store.interrupted_job_ids) == {"job-interrupted-render", "job-interrupted-analyze-nokey"}
        assert fresh_store.jobs["job-interrupted-render"]["status"] == "rendering"
        assert fresh_store.jobs["job-interrupted-render"]["clips"][0]["status"] == "queued"

        spawned = []

        def fake_spawn(coro):
            coro.close()
            spawned.append(coro)

        monkeypatch.setattr(main, "PUBLIC_MODE", True)
        recovered = await main.recover_interrupted_jobs(target_store=fresh_store, spawn_fn=fake_spawn)

        assert recovered == ["job-interrupted-render"]
        assert len(spawned) == 1
        assert fresh_store.jobs["job-interrupted-render"]["status"] == "queued"
        assert fresh_store.jobs["job-interrupted-analyze-nokey"]["status"] == "error"
        assert "Coba Lagi" in fresh_store.jobs["job-interrupted-analyze-nokey"]["error"]

    asyncio.run(_test())


def test_resume_or_retry_render_only_renders_incomplete_clips(tmp_path, monkeypatch):
    async def _test():
        jobs_dir = tmp_path / "jobs"
        monkeypatch.setattr(store, "DATA_DIR", jobs_dir)

        job = {
            "id": "job-partial-render",
            "name": "Partial",
            "source_type": "upload",
            "created_at": 1000.0,
            "status": "error",
            "stage": "Gagal",
            "progress": 0.5,
            "error": "Render terputus",
            "source": "source.mp4",
            "meta": {"duration": 30.0, "width": 1080, "height": 1920, "fps": 30.0, "has_audio": True},
            "clips": [
                {"id": "done1", "status": "ready", "file": "clips/clip_done1.mp4", "error": None},
                {"id": "err1", "status": "error", "file": None, "error": "ffmpeg crash"},
            ],
            "logs": [],
            "options": {"aspect": "9:16", "layout": "face"},
        }
        jdir = _write_job(jobs_dir, job)
        (jdir / "source.mp4").write_bytes(b"video")
        (jdir / "clips" / "clip_done1.mp4").write_bytes(b"rendered")
        store.jobs[job["id"]] = job

        rendered_ids = []

        async def fake_render(j, clip):
            rendered_ids.append(clip["id"])
            clip["status"] = "ready"
            clip["file"] = f"clips/clip_{clip['id']}.mp4"
            clip["error"] = None

        try:
            with patch("app.pipeline.render", side_effect=fake_render):
                await pipeline.resume_or_retry(job)

            assert rendered_ids == ["err1"]
            assert job["status"] == "done"
            assert job["error"] is None
        finally:
            store.jobs.pop(job["id"], None)

    asyncio.run(_test())


def test_api_retry_job_endpoint_respects_state_and_resumes(tmp_path, monkeypatch):
    jobs_dir = tmp_path / "jobs"
    monkeypatch.setattr(store, "DATA_DIR", jobs_dir)
    monkeypatch.setattr(main, "PUBLIC_MODE", False)
    monkeypatch.setenv("GEMINI_API_KEY", "test-key")

    job = {
        "id": "job-retry-api",
        "name": "Retry API",
        "source_type": "url",
        "source_url": "https://youtube.com/watch?v=abc",
        "created_at": 1000.0,
        "status": "error",
        "stage": "Gagal",
        "progress": 0.0,
        "error": "Gemini API (400): API key not valid.",
        "source": "source.mp4",
        "meta": {"duration": 30.0, "width": 1080, "height": 1920, "fps": 30.0, "has_audio": True},
        "clips": [],
        "logs": [],
        "options": {"aspect": "9:16", "layout": "face"},
    }
    jdir = _write_job(jobs_dir, job)
    (jdir / "source.mp4").write_bytes(b"video")
    store.jobs[job["id"]] = job

    client = TestClient(main.app)
    try:
        with patch("app.pipeline.resume_or_retry", new=AsyncMock(return_value=None)):
            res = client.post(f"/api/jobs/{job['id']}/retry")
            assert res.status_code == 200
            data = res.json()
            assert data["status"] == "queued"
            assert data["error"] is None

            # Calling retry while queued/running should return 409 Conflict
            res_conflict = client.post(f"/api/jobs/{job['id']}/retry")
            assert res_conflict.status_code == 409
    finally:
        store.jobs.pop(job["id"], None)
