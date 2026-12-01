import asyncio
from pathlib import Path
from unittest.mock import patch

import pytest

from app import media, pipeline, security
from app.jobs import store


def test_concurrency_semaphore_limits_renders_and_sets_queued_status(tmp_path):
    async def _test():
        job_id = "test-job-conc"
        job_dir = tmp_path / "jobs" / job_id
        (job_dir / "clips").mkdir(parents=True, exist_ok=True)
        fake_source = job_dir / "source.mp4"
        fake_source.write_bytes(b"dummy video data")

        job = {
            "id": job_id,
            "name": "conc_test",
            "source": "source.mp4",
            "source_type": "upload",
            "options": {"aspect": "9:16", "layout": "crop", "subtitles": False, "remove_silence": False},
            "meta": {"width": 1080, "height": 1920, "duration": 60.0, "has_audio": False, "fps": 30.0},
            "status": "rendering",
            "stage": "Merender klip…",
            "progress": 0.0,
            "error": None,
            "clips": [],
            "logs": [],
        }
        store.jobs[job_id] = job

        clip1 = pipeline.new_clip(job, 0, 10, "Clip 1")
        clip2 = pipeline.new_clip(job, 10, 20, "Clip 2")

        render1_started = asyncio.Event()
        render1_can_finish = asyncio.Event()
        max_active_renders = 0
        active_renders = 0

        async def mock_render_clip(*args, **kwargs):
            nonlocal active_renders, max_active_renders
            active_renders += 1
            max_active_renders = max(max_active_renders, active_renders)
            render1_started.set()
            await render1_can_finish.wait()
            active_renders -= 1

        # Force semaphore limit to 1
        test_sem = asyncio.Semaphore(1)
        with patch.object(pipeline, "render_lock", test_sem), \
             patch("app.media.render_clip", side_effect=mock_render_clip), \
             patch.object(store, "dir", return_value=job_dir):

            t1 = asyncio.create_task(pipeline.render(job, clip1))
            t2 = asyncio.create_task(pipeline.render(job, clip2))

            # Wait until clip1 has started rendering and acquired semaphore
            await render1_started.wait()
            # Give event loop a cycle so clip2 attempts to acquire semaphore
            await asyncio.sleep(0.05)

            # Clip 1 is rendering
            assert clip1["status"] == "rendering"

            # Clip 2 MUST be waiting in queue with status "queued" and stage "Menunggu antrean..."
            assert clip2["status"] == "queued"
            assert clip2["stage"] == "Menunggu antrean..."

            # Now let clip1 complete
            render1_can_finish.set()
            await asyncio.gather(t1, t2)

            # Both clips should now be done/ready
            assert clip1["status"] == "ready"
            assert clip2["status"] == "ready"
            # Concurrency must not have exceeded 1
            assert max_active_renders == 1

        store.jobs.pop(job_id, None)

    asyncio.run(_test())


def test_run_ffmpeg_kills_process_on_timeout(monkeypatch):
    async def _test():
        monkeypatch.setattr(security, "execution_timeout_seconds", lambda: 0.2)

        # We call run_ffmpeg with args that would sleep for 10 seconds (using -re to throttle to real time)
        with pytest.raises(media.FFmpegTimeoutError) as exc_info:
            await media.run_ffmpeg(["-re", "-f", "lavfi", "-i", "nullsrc=s=128x128:d=10", "-f", "null", "-"],
                                   duration=10.0, timeout=0.2)

        assert "melebihi batas waktu" in str(exc_info.value)

    asyncio.run(_test())


def test_probe_times_out_and_raises():
    async def _test():
        fake_path = Path("/dev/zero")
        with pytest.raises(media.FFmpegTimeoutError):
            await media.probe(fake_path, timeout=0.1)

    asyncio.run(_test())


def test_pipeline_render_handles_timeout_gracefully(tmp_path):
    async def _test():
        job_id = "test-job-timeout"
        job_dir = tmp_path / "jobs" / job_id
        (job_dir / "clips").mkdir(parents=True, exist_ok=True)
        fake_source = job_dir / "source.mp4"
        fake_source.write_bytes(b"dummy video data")

        job = {
            "id": job_id,
            "name": "timeout_test",
            "source": "source.mp4",
            "source_type": "upload",
            "options": {"aspect": "9:16", "layout": "crop", "subtitles": False, "remove_silence": False},
            "meta": {"width": 1080, "height": 1920, "duration": 60.0, "has_audio": False, "fps": 30.0},
            "status": "rendering",
            "stage": "Merender klip…",
            "progress": 0.0,
            "error": None,
            "clips": [],
            "logs": [],
        }
        store.jobs[job_id] = job
        clip = pipeline.new_clip(job, 0, 10, "Hanging Clip")

        async def mock_render_hang(*args, **kwargs):
            await asyncio.sleep(10)

        with patch.object(security, "execution_timeout_seconds", return_value=0.2), \
             patch.object(security, "execution_timeout_minutes", return_value=1), \
             patch("app.media.render_clip", side_effect=mock_render_hang), \
             patch.object(store, "dir", return_value=job_dir):

            await pipeline.render(job, clip)

            # Clip status must be error and log must indicate timeout
            assert clip["status"] == "error"
            assert "melebihi batas waktu" in clip["error"]

        store.jobs.pop(job_id, None)

    asyncio.run(_test())


def test_gemini_client_sets_timeout_in_milliseconds(monkeypatch):
    from google.genai import _api_client
    from app import gemini

    monkeypatch.setattr(security, "ai_timeout_seconds", lambda: 120)
    c = gemini.client("dummy-key")
    timeout_ms = c._api_client._http_options.timeout
    assert timeout_ms == 120_000
    assert _api_client.get_timeout_in_seconds(timeout_ms) == 120.0


def test_pipeline_gemini_analyzing_updates_progress(tmp_path, monkeypatch):
    import time as time_mod
    from types import SimpleNamespace
    from app import analysis, gemini

    async def _test():
        job_id = "test-job-gemini-progress"
        job_dir = tmp_path / "jobs" / job_id
        (job_dir / "clips").mkdir(parents=True, exist_ok=True)
        fake_src = job_dir / "source.mp4"
        fake_src.write_bytes(b"video")

        job = {
            "id": job_id,
            "name": "gemini_progress",
            "source": "source.mp4",
            "source_type": "upload",
            "options": {"aspect": "9:16", "layout": "crop", "subtitles": False, "remove_silence": False, "min_len": 10, "max_len": 30},
            "meta": None,
            "status": "queued",
            "stage": "Antrean",
            "progress": 0.0,
            "error": None,
            "clips": [],
            "logs": [],
            "_ai_context": {"provider": "gemini", "key": "dummy-key", "model": "gemini-3.8-flash"},
        }
        store.jobs[job_id] = job
        analyzing_progress = []
        orig_progress = store.progress

        async def spy_progress(j, value, stage=None, clip_id=None):
            if j.get("status") == "analyzing" and clip_id is None:
                analyzing_progress.append((value, stage))
            await orig_progress(j, value, stage=stage, clip_id=clip_id)

        async def fake_prepare_source(j, upload_path, url):
            meta = {"width": 1080, "height": 1920, "duration": 60.0, "has_audio": True, "fps": 30.0}
            j["meta"] = meta
            return fake_src, meta

        async def fake_make_proxy(src, dst, duration, on_p):
            dst.write_bytes(b"proxy")

        def fake_upload_video(key, proxy, on_state, on_progress=None):
            if on_progress:
                on_progress(0.25)
            on_state("Gemini sedang memproses video (1 dtk)…")
            if on_progress:
                on_progress(0.40)
            return SimpleNamespace(name="files/123", uri="https://example.invalid/files/123", mime_type="video/mp4")

        def fake_analyze(*args, **kwargs):
            time_mod.sleep(0.18)
            clip_sugg = SimpleNamespace(start=0.0, end=15.0, title="Clip 1", hook="Hook", reason="Good", score=9, hashtags=[], captions=[])
            res = SimpleNamespace(summary="Summary", clips=[clip_sugg])
            usage = {"provider": "gemini", "model": "gemini-3.8-flash", "prompt_tokens": 10, "output_tokens": 5, "thoughts_tokens": 0}
            return res, usage

        async def fake_render(j, c):
            c.update(status="ready", progress=1.0)

        monkeypatch.setattr(store, "dir", lambda jid: job_dir)
        monkeypatch.setattr(store, "progress", spy_progress)
        monkeypatch.setattr(pipeline, "ANALYZE_PROGRESS_INTERVAL", 0.04)
        monkeypatch.setattr(pipeline, "prepare_source", fake_prepare_source)
        monkeypatch.setattr(media, "make_proxy", fake_make_proxy)
        monkeypatch.setattr(gemini, "upload_video", fake_upload_video)
        monkeypatch.setattr(gemini, "delete_file", lambda k, f: None)
        monkeypatch.setattr(analysis, "analyze", fake_analyze)
        monkeypatch.setattr(pipeline, "render", fake_render)

        await pipeline.run(job, fake_src, None)

        values = [p for p, _ in analyzing_progress]
        assert any(0.20 <= p <= 0.40 for p in values)
        assert any(0.40 < p < 1.0 for p in values)
        assert 1.0 in values
        store.jobs.pop(job_id, None)

    asyncio.run(_test())
