"""Fitur pendukung galeri proyek: sampul thumbnail.png dan render ulang per klip."""
import asyncio
import json
import shutil
import subprocess
from pathlib import Path
from unittest.mock import AsyncMock, patch

import pytest
from fastapi.testclient import TestClient

from app import main, media, pipeline
from app.jobs import store

META = {"duration": 30.0, "width": 1280, "height": 720, "fps": 30.0, "has_audio": False}


def _clip(cid: str, start: float, end: float) -> dict:
    return {
        "id": cid, "title": cid, "start": start, "end": end, "hook": "", "reason": "",
        "score": 80, "hashtags": [], "status": "ready", "progress": 1.0, "stage": "",
        "error": None, "file": f"clips/{cid}.mp4", "srt": None, "vtt": None,
    }


def _job(job_id: str) -> dict:
    return {
        "id": job_id, "name": "Gallery", "source_type": "upload", "created_at": 1000.0,
        "status": "done", "stage": "Selesai", "progress": 1.0, "error": None,
        "source": "source.mp4", "meta": dict(META), "logs": [],
        "clips": [_clip("aaa", 1.0, 11.0), _clip("bbb", 12.0, 22.0)],
        "options": {"aspect": "9:16", "layout": "face"},
        "owner_session_id": "owner-secret-session",
    }


@pytest.fixture
def job_on_disk(tmp_path, monkeypatch):
    jobs_dir = tmp_path / "jobs"
    monkeypatch.setattr(store, "DATA_DIR", jobs_dir)
    monkeypatch.setattr(main, "get_job", lambda job_id, **_: store.jobs[job_id])
    job = _job("job-gallery")
    jdir = jobs_dir / job["id"]
    (jdir / "clips").mkdir(parents=True)
    (jdir / "job.json").write_text(json.dumps(job), encoding="utf-8")
    store.jobs[job["id"]] = job
    yield job, jdir
    store.jobs.pop(job["id"], None)


def test_rerender_only_targets_and_applies_trim_in_one_step(job_on_disk):
    job, _ = job_on_disk
    rendered: list[str] = []

    async def fake_render(_job, clip):
        rendered.append(clip["id"])

    with patch.object(pipeline, "render", new=fake_render):
        res = TestClient(main.app).post(f"/api/jobs/{job['id']}/rerender", json={
            "aspect": "1:1", "layout": "crop", "subtitles": True,
            "target_clip_ids": ["bbb"],
            "clip_ranges": {"bbb": {"start": 13.0, "end": 20.5}, "aaa": {"start": 0, "end": 2}},
        })
    assert res.status_code == 200, res.text
    data = res.json()
    clips = {c["id"]: c for c in data["clips"]}
    assert (clips["bbb"]["start"], clips["bbb"]["end"], clips["bbb"]["status"]) == (13.0, 20.5, "queued")
    # Klip lain tidak disentuh: rentangnya tetap dan tidak masuk antrean.
    assert (clips["aaa"]["start"], clips["aaa"]["end"], clips["aaa"]["status"]) == (1.0, 11.0, "ready")
    assert data["options"]["aspect"] == "1:1"
    assert "owner_session_id" not in data
    assert rendered == ["bbb"]


def test_rerender_rejects_out_of_range_trim(job_on_disk):
    job, _ = job_on_disk
    with patch.object(pipeline, "render", new=AsyncMock()):
        res = TestClient(main.app).post(f"/api/jobs/{job['id']}/rerender", json={
            "aspect": "9:16", "layout": "face", "subtitles": True,
            "target_clip_ids": ["aaa"], "clip_ranges": {"aaa": {"start": 5, "end": 5.5}},
        })
    assert res.status_code == 400
    assert job["clips"][0]["start"] == 1.0


def test_rerender_invalid_range_leaves_other_clips_untouched(job_on_disk):
    job, _ = job_on_disk
    with patch.object(pipeline, "render", new=AsyncMock()):
        res = TestClient(main.app).post(f"/api/jobs/{job['id']}/rerender", json={
            "aspect": "9:16", "layout": "face", "subtitles": True,
            "clip_ranges": {"aaa": {"start": 2, "end": 9}, "bbb": {"start": 12, "end": 99}},
        })
    assert res.status_code == 400
    assert (job["clips"][0]["start"], job["clips"][0]["end"]) == (1.0, 11.0)
    assert job["clips"][0]["status"] == "ready"


def test_rerender_without_targets_renders_every_clip(job_on_disk):
    job, _ = job_on_disk
    rendered: list[str] = []

    async def fake_render(_job, clip):
        rendered.append(clip["id"])

    with patch.object(pipeline, "render", new=fake_render):
        res = TestClient(main.app).post(f"/api/jobs/{job['id']}/rerender", json={
            "aspect": "9:16", "layout": "face", "subtitles": True,
        })
    assert res.status_code == 200
    assert sorted(rendered) == ["aaa", "bbb"]


def test_ensure_thumbnail_records_file_and_skips_when_present(job_on_disk):
    job, jdir = job_on_disk
    calls = []

    async def fake_thumb(src, dst, duration, has_video=True):
        calls.append((src, duration, has_video))
        dst.write_bytes(b"\x89PNG")
        return True

    with patch.object(media, "make_thumbnail", new=fake_thumb):
        asyncio.run(pipeline.ensure_thumbnail(job, jdir / "source.mp4", META))
        asyncio.run(pipeline.ensure_thumbnail(job, jdir / "source.mp4", META))
    assert job["thumbnail"] == "thumbnail.png"
    assert len(calls) == 1 and calls[0][1:] == (30.0, True)


def test_ensure_thumbnail_failure_is_not_fatal(job_on_disk):
    job, jdir = job_on_disk
    with patch.object(media, "make_thumbnail", new=AsyncMock(return_value=False)):
        asyncio.run(pipeline.ensure_thumbnail(job, jdir / "source.mp4", META))
    assert "thumbnail" not in job


def test_thumbnail_is_served_through_media_route(job_on_disk):
    job, jdir = job_on_disk
    (jdir / "thumbnail.png").write_bytes(b"\x89PNG\r\n")
    res = TestClient(main.app).get(f"/media/{job['id']}/thumbnail.png")
    assert res.status_code == 200
    assert res.content.startswith(b"\x89PNG")


@pytest.mark.skipif(not (shutil.which("ffmpeg") or media.FFMPEG), reason="ffmpeg tidak tersedia")
def test_make_thumbnail_with_real_ffmpeg(tmp_path):
    src = tmp_path / "in.mp4"
    subprocess.run([media.FFMPEG, "-hide_banner", "-loglevel", "error", "-f", "lavfi",
                    "-i", "testsrc=size=640x360:rate=10", "-t", "5", "-pix_fmt", "yuv420p",
                    str(src)], check=True)
    dst = tmp_path / "thumbnail.png"
    assert asyncio.run(media.make_thumbnail(src, dst, 5.0)) is True
    header = dst.read_bytes()[:24]
    assert header[:8] == b"\x89PNG\r\n\x1a\n"
    width, height = int.from_bytes(header[16:20], "big"), int.from_bytes(header[20:24], "big")
    assert (width, height) == (480, 270)
    assert asyncio.run(media.make_thumbnail(src, tmp_path / "none.png", 5.0, has_video=False)) is False
