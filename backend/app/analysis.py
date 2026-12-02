"""Pemilihan momen klip oleh AI, bisa lewat Gemini, Claude (Anthropic), atau ChatGPT (OpenAI).

Perbedaan penting antar penyedia:
- Gemini bisa menonton video langsung (gambar + suara) lewat Files API.
- Claude dan ChatGPT tidak menerima video. Untuk keduanya, video diubah dulu jadi
  transkrip bertimestamp (Whisper lokal) + beberapa frame sebagai gambar.

Skema jawaban sama untuk semua penyedia, jadi sisa pipeline tidak perlu tahu bedanya.
"""
from __future__ import annotations

import base64
import os
import shutil
import subprocess
from pathlib import Path
from typing import Callable

from pydantic import BaseModel, Field

from . import security
from .media import FFMPEG

MAX_FRAMES = 20
FRAME_WIDTH = 512


class CaptionLine(BaseModel):
    start: float = Field(description="Detik absolut dari awal video")
    end: float = Field(description="Detik absolut dari awal video")
    text: str


class ClipSuggestion(BaseModel):
    title: str = Field(description="Judul yang ditempel di atas video: menjelaskan konteks klip, maks 60 karakter")
    start: float = Field(description="Detik mulai, dihitung dari awal video")
    end: float = Field(description="Detik selesai, dihitung dari awal video")
    hook: str = Field(description="Kalimat pembuka/hook untuk caption media sosial")
    reason: str = Field(description="Alasan singkat kenapa bagian ini menarik")
    score: int = Field(description="Potensi viral 1-100")
    hashtags: list[str]
    captions: list[CaptionLine] = Field(default_factory=list)


class Analysis(BaseModel):
    summary: str
    clips: list[ClipSuggestion]


class AnalysisError(RuntimeError):
    """Jawaban AI tidak bisa dipakai, tapi token tetap terpakai (dibawa di .usage)."""

    def __init__(self, message: str, usage: dict) -> None:
        super().__init__(message)
        self.usage = usage


class AIHighDemandError(RuntimeError):
    """Error sementara ketika layanan AI mengalami high demand, rate limit, atau overloaded."""


HIGH_DEMAND_STATUS_CODES = {429, 500, 502, 503, 504, 529}
HIGH_DEMAND_KEYWORDS = (
    "high demand",
    "overloaded",
    "resource_exhausted",
    "resource exhausted",
    "rate limit",
    "rate_limit",
    "too many requests",
    "temporarily unavailable",
    "service unavailable",
    "try again later",
    "capacity",
    "server is busy",
)
NON_RETRYABLE_QUOTA_KEYWORDS = (
    "insufficient_quota",
    "exceeded your current quota",
    "billing",
    "api_key_invalid",
    "invalid_api_key",
    "permission_denied",
)


def is_high_demand_status(status_code: int | None, message: str = "") -> bool:
    msg = (message or "").lower()
    if any(k in msg for k in NON_RETRYABLE_QUOTA_KEYWORDS):
        return False
    if status_code in HIGH_DEMAND_STATUS_CODES:
        return True
    return any(k in msg for k in HIGH_DEMAND_KEYWORDS)


def is_high_demand_error(exc: Exception) -> bool:
    if isinstance(exc, AIHighDemandError):
        return True
    code = getattr(exc, "code", None) or getattr(exc, "status_code", None)
    status = str(getattr(exc, "status", "") or "")
    msg = f"{status} {getattr(exc, 'message', '') or exc}"
    return is_high_demand_status(code if isinstance(code, int) else None, msg)


# Penyedia yang didukung. "video" = bisa menonton video langsung.
PROVIDERS: dict[str, dict] = {
    "gemini": {"label": "Google Gemini", "env": "GEMINI_API_KEY", "model_env": "GEMINI_MODEL",
               "default_model": "gemini-3.8-flash", "video": True},
    "anthropic": {"label": "Anthropic Claude", "env": "ANTHROPIC_API_KEY", "model_env": "ANTHROPIC_MODEL",
                  "default_model": "claude-opus-5", "video": False},
    "openai": {"label": "OpenAI ChatGPT", "env": "OPENAI_API_KEY", "model_env": "OPENAI_MODEL",
               "default_model": "gpt-5.6-terra", "video": False},
}


def provider() -> str:
    name = os.environ.get("AI_PROVIDER", "").strip().lower()
    return name if name in PROVIDERS else "gemini"


def model_name(name: str | None = None) -> str:
    spec = PROVIDERS[name or provider()]
    return os.environ.get(spec["model_env"], "").strip() or spec["default_model"]


def api_key(name: str | None = None) -> str:
    spec = PROVIDERS[name or provider()]
    key = os.environ.get(spec["env"], "").strip()
    if not key:
        raise RuntimeError(f"API key {spec['label']} belum diisi ({spec['env']}). Buka Pengaturan.")
    return key


def needs_transcript(name: str | None = None) -> bool:
    """Claude & ChatGPT butuh transkrip lokal karena tidak bisa menonton video."""
    return not PROVIDERS[name or provider()]["video"]


def build_prompt(opts: dict, duration: float, has_media: bool) -> str:
    captions = (
        "Untuk setiap klip, isi `captions` dengan transkrip ucapan per kalimat pendek "
        "(maks ~8 kata per baris) beserta waktu mulai/selesai dalam detik absolut, "
        "dalam bahasa asli pembicara."
        if opts.get("subtitles") and has_media else
        "Biarkan `captions` berupa list kosong (subtitle dibuat terpisah di komputer ini)."
    )
    extra = f"\nInstruksi tambahan dari pengguna: {opts['instructions']}" if opts.get("instructions") else ""
    sumber = ("Tonton video ini (gambar + suara) dari awal sampai akhir."
              if has_media else
              "Kamu diberi transkrip lengkap video beserta waktunya, dan beberapa frame sebagai gambaran visual.")
    return f"""Kamu adalah editor video pendek profesional untuk TikTok, Instagram Reels, dan YouTube Shorts.

{sumber} Durasi total: {duration:.1f} detik.

Pilih {opts['num_clips']} momen terbaik untuk dijadikan klip pendek yang berdiri sendiri:
- Durasi tiap klip antara {opts['min_len']} dan {opts['max_len']} detik.
- Mulai tepat di awal kalimat/ide dan selesai setelah kalimat tuntas (jangan terpotong di tengah kata).
- Utamakan hook kuat di 3 detik pertama, emosi, insight, humor, atau pernyataan kontroversial.
- Klip tidak boleh saling tumpang tindih.
- Semua waktu dalam DETIK (angka desimal) dihitung dari awal video, bukan format MM:SS.
- Judul, hook, alasan, dan hashtag ditulis dalam Bahasa Indonesia.
- Judul akan ditempel di bagian atas video. Buat judul yang langsung menjelaskan konteks
  (siapa/apa yang dibahas) bagi penonton yang tidak menonton video aslinya, maks 60 karakter,
  tanpa emoji dan tanpa tanda kutip.
{captions}{extra}

Urutkan dari skor tertinggi."""


def transcript_text(words: list[dict], max_chars: int = 120_000) -> str:
    """Transkrip bertimestamp, satu baris per ~12 kata, supaya AI bisa menunjuk waktu."""
    lines, chunk = [], []
    for w in words:
        chunk.append(w)
        if len(chunk) >= 12 or w["word"][-1:] in ".?!":
            lines.append(f"[{chunk[0]['start']:.1f}] " + " ".join(x["word"] for x in chunk))
            chunk = []
    if chunk:
        lines.append(f"[{chunk[0]['start']:.1f}] " + " ".join(x["word"] for x in chunk))
    text = "\n".join(lines)
    if len(text) > max_chars:  # video sangat panjang: potong di tengah, beri penanda
        head, tail = text[: max_chars // 2], text[-max_chars // 2:]
        text = f"{head}\n[... sebagian transkrip dilewati karena terlalu panjang ...]\n{tail}"
    return text


def sample_frames(src: Path, duration: float, work_dir: Path, count: int = MAX_FRAMES) -> list[tuple[float, bytes]]:
    """Ambil beberapa frame JPEG kecil sebagai gambaran visual untuk model yang tidak bisa menonton video."""
    if duration <= 0 or count <= 0:
        return []
    interval = max(5.0, duration / count)
    out_dir = work_dir / "frames"
    shutil.rmtree(out_dir, ignore_errors=True)
    out_dir.mkdir(parents=True)
    extract_timeout = max(300, int(duration * 0.5), security.execution_timeout_seconds())
    try:
        subprocess.run(
            [FFMPEG, "-hide_banner", "-loglevel", "error", "-y", "-i", str(src),
             "-vf", f"fps=1/{interval:.3f},scale={FRAME_WIDTH}:-2", "-q:v", "6",
             str(out_dir / "f_%03d.jpg")],
            check=True,
            timeout=extract_timeout,
        )
    except subprocess.TimeoutExpired as e:
        raise RuntimeError(f"Ekstraksi frame video melebihi batas waktu ({int(extract_timeout)} detik).") from e
    frames = []
    for i, path in enumerate(sorted(out_dir.glob("f_*.jpg"))[:count]):
        frames.append((i * interval, path.read_bytes()))
    return frames


def b64(data: bytes) -> str:
    return base64.standard_b64encode(data).decode()


def analyze(source: Path | object, opts: dict, duration: float, words: list[dict] | None = None,
            frames: list[tuple[float, bytes]] | None = None,
            on_state: Callable[[str], None] | None = None,
            provider_name: str | None = None, api_key_value: str | None = None,
            model: str | None = None) -> tuple[Analysis, dict]:
    """Jalankan analisis dengan konfigurasi global atau konteks request."""
    name = provider_name or provider()
    key = api_key_value or api_key(name)
    selected_model = model or model_name(name)
    if name == "gemini":
        from . import gemini

        return gemini.analyze(key, selected_model, source, opts, duration)
    if name == "anthropic":
        from . import provider_anthropic

        return provider_anthropic.analyze(key, selected_model, opts, duration, words or [], frames or [])
    from . import provider_openai

    return provider_openai.analyze(key, selected_model, opts, duration, words or [], frames or [])


def list_models(name: str | None = None, api_key_value: str | None = None) -> list[str]:
    name = name or provider()
    key = api_key_value or api_key(name)
    if name == "gemini":
        from . import gemini

        return gemini.list_models(key)
    if name == "anthropic":
        from . import provider_anthropic

        return provider_anthropic.list_models(key)
    from . import provider_openai

    return provider_openai.list_models(key)
