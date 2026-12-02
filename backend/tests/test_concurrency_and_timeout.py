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
            usage = {"t": time_mod.time(), "provider": "gemini", "model": "gemini-3.8-flash", "prompt_tokens": 10, "output_tokens": 5, "thoughts_tokens": 0}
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
        assert job["status"] == "done"
        assert any(0.20 <= p <= 0.40 for p in values)
        assert any(0.40 < p < 1.0 for p in values)
        assert 1.0 in values
        store.jobs.pop(job_id, None)

    asyncio.run(_test())


def test_is_high_demand_error_classification():
    from google.genai import errors as genai_errors
    from app import analysis

    err_503 = genai_errors.APIError(503, {"error": {"message": "This model is currently experiencing high demand."}})
    err_429 = genai_errors.APIError(429, {"error": {"message": "RESOURCE_EXHAUSTED"}})
    err_400 = genai_errors.APIError(400, {"error": {"message": "API_KEY_INVALID"}})

    assert analysis.is_high_demand_error(err_503) is True
    assert analysis.is_high_demand_error(err_429) is True
    assert analysis.is_high_demand_error(err_400) is False
    assert analysis.is_high_demand_error(analysis.AIHighDemandError("Claude API (529): Overloaded")) is True
    assert analysis.is_high_demand_status(429, "You exceeded your current quota, insufficient_quota") is False


def test_pipeline_requeues_to_back_after_other_users_on_high_demand(tmp_path, monkeypatch):
    from types import SimpleNamespace
    from google.genai import errors as genai_errors
    from app import analysis, gemini

    async def _test():
        monkeypatch.setenv("AI_RETRY_DELAYS_SECONDS", "0.15")
        monkeypatch.setenv("AI_HIGH_DEMAND_MAX_RETRIES", "2")
        monkeypatch.setattr(pipeline, "pipeline_lock", asyncio.Semaphore(1))
        monkeypatch.setattr(pipeline, "ANALYZE_PROGRESS_INTERVAL", 0.05)

        def make_job(jid):
            jdir = tmp_path / "jobs" / jid
            (jdir / "clips").mkdir(parents=True, exist_ok=True)
            src = jdir / "source.mp4"
            src.write_bytes(b"video")
            job = {
                "id": jid,
                "name": jid,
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
                "_ai_context": {"provider": "gemini", "key": f"key-{jid}", "model": "gemini-3.8-flash"},
            }
            store.jobs[jid] = job
            return job, src

        job_a, src_a = make_job("job-user-1")
        job_b, src_b = make_job("job-user-2")

        prepare_calls = {"job-user-1": 0, "job-user-2": 0}
        proxy_calls = {"job-user-1": 0, "job-user-2": 0}
        analyze_attempts = {"job-user-1": 0, "job-user-2": 0}
        completion_order = []

        monkeypatch.setattr(store, "dir", lambda jid: tmp_path / "jobs" / jid)

        async def fake_prepare_source(j, upload_path, url):
            prepare_calls[j["id"]] += 1
            meta = {"width": 1080, "height": 1920, "duration": 60.0, "has_audio": True, "fps": 30.0}
            j["meta"] = meta
            return tmp_path / "jobs" / j["id"] / "source.mp4", meta

        async def fake_make_proxy(src, dst, duration, on_p):
            proxy_calls[dst.parent.name] += 1
            dst.write_bytes(b"proxy")

        def fake_upload_video(key, proxy, on_state, on_progress=None):
            jid = "job-user-1" if key == "key-job-user-1" else "job-user-2"
            return SimpleNamespace(name=f"files/{jid}", uri=f"https://example.invalid/{jid}", mime_type="video/mp4")

        def fake_analyze(source, opts, duration, words, frames, on_state, provider_name=None, api_key_value=None, model=None):
            jid = "job-user-1" if api_key_value == "key-job-user-1" else "job-user-2"
            analyze_attempts[jid] += 1
            if jid == "job-user-1" and analyze_attempts[jid] == 1:
                raise genai_errors.APIError(503, {"error": {"message": "Model experiencing high demand"}})
            clip_sugg = SimpleNamespace(start=0.0, end=15.0, title=f"Clip {jid}", hook="H", reason="R", score=90, hashtags=[], captions=[])
            res = SimpleNamespace(summary="OK", clips=[clip_sugg])
            usage = {"t": 1700000000.0, "provider": "gemini", "model": "gemini-3.8-flash", "prompt_tokens": 10, "output_tokens": 5, "thoughts_tokens": 0}
            return res, usage

        async def fake_render(j, c):
            c.update(status="ready", progress=1.0)
            if j["id"] not in completion_order:
                completion_order.append(j["id"])

        monkeypatch.setattr(pipeline, "prepare_source", fake_prepare_source)
        monkeypatch.setattr(media, "make_proxy", fake_make_proxy)
        monkeypatch.setattr(gemini, "upload_video", fake_upload_video)
        monkeypatch.setattr(gemini, "delete_file", lambda k, f: None)
        monkeypatch.setattr(analysis, "analyze", fake_analyze)
        monkeypatch.setattr(pipeline, "render", fake_render)

        t1 = asyncio.create_task(pipeline.run(job_a, src_a, None))
        await asyncio.sleep(0.02)
        t2 = asyncio.create_task(pipeline.run(job_b, src_b, None))
        await asyncio.gather(t1, t2)

        assert job_a["status"] == "done"
        assert job_b["status"] == "done"
        assert job_a["requeued_count"] == 1
        assert completion_order == ["job-user-2", "job-user-1"]
        assert prepare_calls == {"job-user-1": 1, "job-user-2": 1}
        assert proxy_calls == {"job-user-1": 1, "job-user-2": 1}
        assert analyze_attempts == {"job-user-1": 2, "job-user-2": 1}

        store.jobs.pop("job-user-1", None)
        store.jobs.pop("job-user-2", None)

    asyncio.run(_test())


def test_pipeline_fails_after_max_high_demand_retries_and_skips_non_transient(tmp_path, monkeypatch):
    from types import SimpleNamespace
    from google.genai import errors as genai_errors
    from app import analysis, gemini

    async def _test():
        monkeypatch.setenv("AI_RETRY_DELAYS_SECONDS", "0.05")
        monkeypatch.setenv("AI_HIGH_DEMAND_MAX_RETRIES", "1")
        monkeypatch.setattr(pipeline, "pipeline_lock", asyncio.Semaphore(1))
        monkeypatch.setattr(pipeline, "ANALYZE_PROGRESS_INTERVAL", 0.05)

        def setup_job(jid):
            jdir = tmp_path / "jobs" / jid
            jdir.mkdir(parents=True, exist_ok=True)
            src = jdir / "source.mp4"
            src.write_bytes(b"video")
            job = {
                "id": jid,
                "name": jid,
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
                "_ai_context": {"provider": "gemini", "key": "k", "model": "gemini-3.8-flash"},
            }
            store.jobs[jid] = job
            return job, jdir, src

        monkeypatch.setattr(store, "dir", lambda jid: tmp_path / "jobs" / jid)

        async def fake_prepare_source(j, upload_path, url):
            meta = {"width": 1080, "height": 1920, "duration": 60.0, "has_audio": True, "fps": 30.0}
            j["meta"] = meta
            return tmp_path / "jobs" / j["id"] / "source.mp4", meta

        async def fake_make_proxy(src, dst, duration, on_p):
            dst.write_bytes(b"proxy")

        monkeypatch.setattr(pipeline, "prepare_source", fake_prepare_source)
        monkeypatch.setattr(media, "make_proxy", fake_make_proxy)
        monkeypatch.setattr(gemini, "upload_video", lambda *a, **kw: SimpleNamespace(name="files/1", uri="u", mime_type="video/mp4"))
        monkeypatch.setattr(gemini, "delete_file", lambda k, f: None)

        # 1. Exhausts retries on persistent 503
        attempts = [0]

        def always_503(*a, **kw):
            attempts[0] += 1
            raise genai_errors.APIError(503, {"error": {"message": "high demand"}})

        monkeypatch.setattr(analysis, "analyze", always_503)
        j1, d1, s1 = setup_job("job-exhaust")
        await pipeline.run(j1, s1, None)
        assert attempts[0] == 2
        assert j1["status"] == "error"
        assert "_ai_context" not in j1
        assert not (d1 / "proxy.mp4").exists()

        # 2. Permanent 400 error fails immediately without retrying
        bad_attempts = [0]

        def invalid_key(*a, **kw):
            bad_attempts[0] += 1
            raise genai_errors.APIError(400, {"error": {"message": "API_KEY_INVALID"}})

        monkeypatch.setattr(analysis, "analyze", invalid_key)
        j2, d2, s2 = setup_job("job-bad-key")
        await pipeline.run(j2, s2, None)
        assert bad_attempts[0] == 1
        assert j2["status"] == "error"
        assert "_ai_context" not in j2

        store.jobs.pop("job-exhaust", None)
        store.jobs.pop("job-bad-key", None)

    asyncio.run(_test())
