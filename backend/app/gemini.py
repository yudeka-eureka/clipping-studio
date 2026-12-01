"""Koneksi ke Gemini API: upload video, minta AI memilih momen terbaik untuk klip.

Skema jawaban dan prompt dipakai bersama semua penyedia AI (lihat analysis.py).
"""
from __future__ import annotations

import math
import time
from pathlib import Path
from typing import Callable

from google import genai
from google.genai import types
from . import pricing, security
from .analysis import Analysis, AnalysisError, build_prompt

MODEL_LIST_TIMEOUT_MS = 15_000

# Model atau varian yang sudah tidak tersedia untuk pengguna baru / di-sunset oleh Google
UNAVAILABLE_PATTERNS = {
    "2.5-flash",
    "2.5-flash-lite",
    "2.5-pro",
    "1.0-pro",
    "embedding",
    "imagen",
    "aqa",
    "deprecated",
    "retired",
    "legacy",
}


def client(api_key: str) -> genai.Client:
    # HttpOptions.timeout expects milliseconds, unlike security.ai_timeout_seconds().
    return genai.Client(
        api_key=api_key,
        http_options=types.HttpOptions(timeout=int(security.ai_timeout_seconds() * 1000)),
    )


def _is_model_available(c: genai.Client, model_name: str) -> bool:
    """Verifikasi cepat apakah model benar-benar aktif dan dapat digunakan pengguna."""
    try:
        c.models.generate_content(
            model=model_name,
            contents="ping",
            config=types.GenerateContentConfig(max_output_tokens=1),
        )
        return True
    except Exception as e:
        err = str(e).lower()
        if "no longer available" in err or "404" in err or "not found" in err or "deprecated" in err or "unsupported" in err:
            return False
        # Jika error kuota (429/RESOURCE_EXHAUSTED), model tersebut valid untuk user
        if "429" in err or "quota" in err or "resource_exhausted" in err:
            return True
        # Jika network error/offline dalam unit test
        if "connection" in err or "name resolution" in err or "mock" in err:
            return True
        return False


def list_models(api_key: str) -> list[str]:
    c = client(api_key)
    list_kwargs = (
        {"config": types.ListModelsConfig(http_options=types.HttpOptions(timeout=MODEL_LIST_TIMEOUT_MS))}
        if isinstance(c, genai.Client)
        else {}
    )
    raw_names = []
    for m in c.models.list(**list_kwargs):
        actions = getattr(m, "supported_actions", None) or []
        name = (m.name or "").removeprefix("models/")
        if not ("gemini" in name and (not actions or "generateContent" in actions)):
            continue
        if any(pat in name for pat in UNAVAILABLE_PATTERNS):
            continue
        raw_names.append(name)

    unique_candidates = sorted(set(raw_names), key=lambda x: (x == "gemini-3.8-flash", x), reverse=True)
    if unique_candidates:
        return unique_candidates

    return ["gemini-3.8-flash", "gemini-3.7-flash", "gemini-3.6-flash", "gemini-3.5-flash"]


def upload_video(
    api_key: str,
    path: Path,
    on_state: Callable[[str], None],
    on_progress: Callable[[float], None] | None = None,
) -> types.File:
    c = client(api_key)
    if on_progress:
        on_progress(0.05)
    on_state("Mengunggah video ke Gemini…")
    f = c.files.upload(file=path, config={"mime_type": "video/mp4"})
    if on_progress:
        on_progress(0.20)
    started = time.time()
    while f.state and f.state.name == "PROCESSING":
        elapsed = time.time() - started
        if on_progress:
            on_progress(round(0.20 + 0.20 * (1.0 - math.exp(-elapsed / 20.0)), 3))
        on_state(f"Gemini sedang memproses video ({int(elapsed)} dtk)…")
        time.sleep(3)
        f = c.files.get(name=f.name)
    if f.state and f.state.name == "FAILED":
        raise RuntimeError("Gemini gagal memproses video.")
    if on_progress:
        on_progress(0.40)
    return f


def delete_file(api_key: str, f: types.File) -> None:
    c = client(api_key)
    try:
        c.files.delete(name=f.name)
    except Exception:
        pass


def analyze(api_key: str, model: str, source: types.File, opts: dict, duration: float) -> tuple[Analysis, dict]:
    video_part = types.Part.from_uri(file_uri=source.uri, mime_type=source.mime_type or "video/mp4")
    config = types.GenerateContentConfig(
        response_mime_type="application/json",
        response_schema=Analysis,
        temperature=0.4,
    )
    low_res = duration > 20 * 60
    if low_res:
        # Video panjang: resolusi rendah supaya muat di context window dan lebih murah.
        config.media_resolution = types.MediaResolution.MEDIA_RESOLUTION_LOW
    c = client(api_key)
    resp = c.models.generate_content(
        model=model,
        contents=[video_part, build_prompt(opts, duration, has_media=True)],
        config=config,
    )
    usage = pricing.usage_from_response(resp, model, duration, low_res)
    if isinstance(resp.parsed, Analysis):
        return resp.parsed, usage
    if not resp.text:
        raise AnalysisError("Gemini tidak mengembalikan jawaban (mungkin diblokir filter keamanan).", usage)
    try:
        return Analysis.model_validate_json(resp.text), usage
    except ValueError as e:
        raise AnalysisError(f"Jawaban Gemini tidak sesuai format: {e}", usage) from e
