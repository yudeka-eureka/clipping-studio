"""Alur kerja: sumber video → analisis AI (Gemini/Claude/ChatGPT) → render klip."""
from __future__ import annotations

import asyncio
import base64
import math
import os
import re
import shutil
import time
import uuid
from pathlib import Path
from typing import Callable

import yt_dlp
from google.genai import errors as genai_errors

from . import analysis, branding, buffer, facetrack, gemini, media, mediahost, pricing, security, silence, transcribe
from .jobs import store

# Satu analisis penuh sekaligus; render klip boleh paralel terbatas.
MAX_CONCURRENT_JOBS = max(1, int(os.environ.get("MAX_CONCURRENT_JOBS", "1")))
MAX_CONCURRENT_RENDERS = max(1, int(os.environ.get("MAX_CONCURRENT_RENDERS", "1")))
ANALYZE_PROGRESS_INTERVAL = 2.0
DEFAULT_AI_RETRY_DELAYS: tuple[float, ...] = (60.0, 180.0, 300.0)
pipeline_lock = asyncio.Semaphore(MAX_CONCURRENT_JOBS)
render_lock = asyncio.Semaphore(MAX_CONCURRENT_RENDERS)


def ai_retry_delays() -> list[float]:
    raw = os.environ.get("AI_RETRY_DELAYS_SECONDS", "").strip()
    if raw:
        parsed: list[float] = []
        for part in raw.split(","):
            try:
                val = float(part.strip())
                if val > 0:
                    parsed.append(val)
            except ValueError:
                continue
        if parsed:
            return parsed
    return list(DEFAULT_AI_RETRY_DELAYS)


def ai_high_demand_max_retries() -> int:
    delays = ai_retry_delays()
    raw = os.environ.get("AI_HIGH_DEMAND_MAX_RETRIES", "").strip()
    if raw:
        try:
            return max(0, min(10, int(raw)))
        except ValueError:
            pass
    return len(delays)


def ai_retry_delay_seconds(attempt_index: int) -> float:
    delays = ai_retry_delays()
    return delays[min(max(0, attempt_index), len(delays) - 1)]


def api_key() -> str:
    return analysis.api_key()


def model_name() -> str:
    return analysis.model_name()


def _default_cookies_paths() -> list[Path]:
    return [
        store.DATA_DIR.parent / "cookies.txt",
        Path(__file__).resolve().parent.parent / "cookies" / "cookies.txt",
    ]


def _resolve_cookies_file_path(raw_path: str) -> Path:
    path = Path(raw_path).expanduser()
    if not path.is_absolute() and not path.exists():
        candidate = Path(__file__).resolve().parent.parent / path
        if candidate.exists():
            return candidate
    return path


_NETSCAPE_HEADER_RE = re.compile(r"^#\s*(?:Netscape\s+)?HTTP\s+Cookie\s+File\b", re.IGNORECASE)


def _decode_cookie_bytes(raw_bytes: bytes) -> str:
    try:
        return raw_bytes.decode("utf-8-sig")
    except UnicodeDecodeError:
        return raw_bytes.decode("latin-1")


def _normalize_netscape_cookies(raw_text: str) -> str:
    text = (raw_text or "").lstrip("\ufeff").replace("\r\n", "\n").replace("\r", "\n")
    lines = text.splitlines()
    while lines and not lines[0].strip():
        lines.pop(0)
    if not lines:
        raise RuntimeError("File cookies yt-dlp kosong.")

    def _is_comment(line: str) -> bool:
        s = line.strip()
        return s.startswith("#") and not s.startswith("#HttpOnly_")

    first_data = next((ln.strip() for ln in lines if ln.strip() and not _is_comment(ln)), "")
    if first_data.startswith(("{", "[")):
        raise RuntimeError(
            "Format cookies adalah JSON, bukan Netscape cookies.txt. Ekspor ulang sebagai format Netscape (.txt)."
        )

    has_netscape_rows = any(
        ln.strip() and not _is_comment(ln) and ln.count("\t") == 6
        for ln in lines
    )
    if not _NETSCAPE_HEADER_RE.match(lines[0]):
        if not has_netscape_rows:
            raise RuntimeError(
                "Isi cookies tidak valid (bukan format Netscape cookies.txt dengan 7 kolom dipisah TAB). "
                "Pastikan Anda mengekspor atau meng-encode isi file cookies.txt, bukan nama file atau format JSON."
            )
        lines.insert(0, "# Netscape HTTP Cookie File")

    return "\n".join(lines) + "\n"


def _decode_b64_cookies(raw_b64: str) -> str:
    cleaned = (raw_b64 or "").strip().strip('"').strip("'")
    cleaned = cleaned.replace("\\n", "").replace("\\r", "")
    cleaned = re.sub(r"\s+", "", cleaned)
    if not cleaned:
        raise RuntimeError("Nilai YTDLP_COOKIES_B64 tidak valid (kosong).")
    # Support URL-safe base64 and missing '=' padding from copy-paste or CLI encoders.
    cleaned = cleaned.replace("-", "+").replace("_", "/")
    cleaned += "=" * (-len(cleaned) % 4)
    try:
        raw_bytes = base64.b64decode(cleaned, validate=True)
    except Exception as exc:
        raise RuntimeError(
            "Nilai YTDLP_COOKIES_B64 tidak valid (harus string base64 dari isi cookies.txt)."
        ) from exc
    return _normalize_netscape_cookies(_decode_cookie_bytes(raw_bytes))


def _resolve_ytdlp_cookies_source() -> tuple[str, str] | None:
    """Resolve configured yt-dlp cookie source from env, data/cookies.txt, or cookies/cookies.txt."""
    cookies_file = os.environ.get("YTDLP_COOKIES_FILE", "").strip()
    if cookies_file:
        path = _resolve_cookies_file_path(cookies_file)
        if not path.is_file():
            raise RuntimeError(f"File cookies yt-dlp tidak ditemukan: {cookies_file}")
        return ("file", str(path))

    for default_path in _default_cookies_paths():
        if default_path.is_file() and default_path.stat().st_size > 0:
            return ("file", str(default_path))

    raw_b64 = os.environ.get("YTDLP_COOKIES_B64", "").strip()
    if raw_b64:
        return ("raw", _decode_b64_cookies(raw_b64))

    raw_cookies = os.environ.get("YTDLP_COOKIES", "").strip()
    if raw_cookies:
        if "\n" not in raw_cookies and "\\n" in raw_cookies:
            raw_cookies = raw_cookies.replace("\\n", "\n")
        return ("raw", raw_cookies + ("\n" if not raw_cookies.endswith("\n") else ""))

    browser_spec = os.environ.get("YTDLP_COOKIES_FROM_BROWSER", "").strip()
    if browser_spec:
        return ("browser", browser_spec)

    return None


def ytdlp_cookies_info() -> dict[str, str | bool]:
    """Return non-sensitive yt-dlp cookie configuration status for diagnostics."""
    cookies_file = os.environ.get("YTDLP_COOKIES_FILE", "").strip()
    if cookies_file:
        path = _resolve_cookies_file_path(cookies_file)
        exists = path.is_file()
        return {
            "configured": exists,
            "source": "env_file",
            "detail": str(path) if exists else f"file tidak ditemukan: {cookies_file}",
        }

    default_paths = _default_cookies_paths()
    for default_path in default_paths:
        if default_path.is_file() and default_path.stat().st_size > 0:
            return {"configured": True, "source": "default_file", "detail": str(default_path)}

    if os.environ.get("YTDLP_COOKIES_B64", "").strip():
        return {"configured": True, "source": "env_b64", "detail": "YTDLP_COOKIES_B64"}

    if os.environ.get("YTDLP_COOKIES", "").strip():
        return {"configured": True, "source": "env_raw", "detail": "YTDLP_COOKIES"}

    browser_spec = os.environ.get("YTDLP_COOKIES_FROM_BROWSER", "").strip()
    if browser_spec:
        return {"configured": True, "source": "browser", "detail": browser_spec}

    return {"configured": False, "source": "none", "detail": str(default_paths[0])}


def _is_youtube_bot_error(exc: Exception) -> bool:
    normalized = str(exc).replace("’", "'").lower()
    return "confirm you're not a bot" in normalized or "sign in to confirm" in normalized


def _detect_js_runtimes() -> dict[str, dict[str, str]]:
    """Detect available JS runtimes on PATH for yt-dlp YouTube challenge solving."""
    runtimes: dict[str, dict[str, str]] = {}
    for name in ("deno", "node", "bun", "quickjs"):
        path = shutil.which(name)
        if path:
            runtimes[name] = {"path": path}
    return runtimes


def ytdlp_js_runtime_info() -> dict[str, object]:
    import importlib.util

    runtimes = list(_detect_js_runtimes().keys())
    has_ejs = importlib.util.find_spec("yt_dlp_ejs") is not None
    return {"runtimes": runtimes, "has_ejs": has_ejs, "ok": bool(runtimes) and has_ejs}


def _youtube_bot_error_message(*, has_cookies: bool) -> str:
    if has_cookies:
        return (
            "Cookies YouTube ditolak atau sudah kedaluwarsa (YouTube masih meminta verifikasi bot). "
            "Ekspor ulang cookies.txt terbaru dari browser yang login YouTube ke data/cookies.txt "
            "atau perbarui YTDLP_COOKIES_FILE."
        )
    return (
        "YouTube meminta verifikasi akun/bot pada IP server ini. "
        "Ekspor cookies YouTube (format Netscape cookies.txt) dari browser Anda, lalu simpan ke "
        "data/cookies.txt atau atur YTDLP_COOKIES_FILE di .env."
    )


def _download(job: dict, url: str, loop: asyncio.AbstractEventLoop) -> Path:
    out_dir = store.dir(job["id"])
    max_filesize = security.max_filesize_bytes()
    max_duration = security.max_duration_seconds()
    reject_reason: str | None = None

    def hook(d: dict) -> None:
        if d["status"] == "downloading":
            downloaded = d.get("downloaded_bytes", 0)
            total = d.get("total_bytes") or d.get("total_bytes_estimate") or 0
            if downloaded > max_filesize:
                raise RuntimeError(
                    f"Ukuran unduhan ({downloaded / (1024 * 1024):.1f} MB) melebihi "
                    f"batas maksimum ({int(max_filesize / (1024 * 1024))} MB)."
                )
            if total and total > max_filesize:
                raise RuntimeError(
                    f"Perkiraan ukuran video ({total / (1024 * 1024):.1f} MB) melebihi "
                    f"batas maksimum ({int(max_filesize / (1024 * 1024))} MB)."
                )
            pct = (downloaded / total) if total else 0
            speed = d.get("_speed_str", "").strip()
            asyncio.run_coroutine_threadsafe(
                store.progress(job, pct, f"Mengunduh video… {speed}"), loop)

    def match_filter(info_dict: dict, *, incomplete: bool = False) -> str | None:
        nonlocal reject_reason
        dur = info_dict.get("duration")
        if dur and dur > max_duration:
            dur_min = int(dur // 60)
            dur_sec = int(dur % 60)
            max_min = int(max_duration // 60)
            reject_reason = (
                f"Durasi video ({dur_min} menit {dur_sec} detik) melebihi "
                f"batas maksimum ({max_min} menit)."
            )
            return reject_reason
        size = info_dict.get("filesize") or info_dict.get("filesize_approx")
        if size and size > max_filesize:
            reject_reason = (
                f"Ukuran video ({size / (1024 * 1024):.1f} MB) melebihi "
                f"batas maksimum ({int(max_filesize / (1024 * 1024))} MB)."
            )
            return reject_reason
        return None

    opts = {
        "format": "bv*[height<=1080][ext=mp4]+ba[ext=m4a]/b[height<=1080][ext=mp4]/bv*[height<=1080]+ba/b[height<=1080]/bv*+ba/b",
        "merge_output_format": "mp4",
        "outtmpl": str(out_dir / "source.%(ext)s"),
        "ffmpeg_location": media.FFMPEG,
        "noplaylist": True,
        "quiet": True,
        "no_warnings": True,
        "max_filesize": max_filesize,
        "match_filter": match_filter,
        "progress_hooks": [hook],
        "socket_timeout": 30,
    }
    js_runtimes = _detect_js_runtimes()
    if js_runtimes:
        opts["js_runtimes"] = js_runtimes
    temp_cookie_file: Path | None = None
    has_cookies = False
    try:
        cookie_source = _resolve_ytdlp_cookies_source()
        if cookie_source:
            kind, value = cookie_source
            if kind in ("file", "raw"):
                out_dir.mkdir(parents=True, exist_ok=True)
                # Normalize & copy per job so read-only Docker mounts and concurrent downloads stay safe.
                raw_text = _decode_cookie_bytes(Path(value).read_bytes()) if kind == "file" else value
                normalized_text = _normalize_netscape_cookies(raw_text)
                temp_cookie_file = out_dir / ".ytdlp_cookies.txt"
                temp_cookie_file.write_text(normalized_text, encoding="utf-8")
                os.chmod(temp_cookie_file, 0o600)
                opts["cookiefile"] = str(temp_cookie_file)
                has_cookies = True
            elif kind == "browser":
                parts = tuple(p.strip() for p in value.split(":", 1) if p.strip())
                if parts:
                    opts["cookiesfrombrowser"] = parts
                    has_cookies = True

        with yt_dlp.YoutubeDL(opts) as ydl:
            info = ydl.extract_info(url, download=True)
            if reject_reason:
                raise RuntimeError(reject_reason)
            job["name"] = info.get("title") or job["name"]
        files = sorted(out_dir.glob("source.*"), key=lambda p: p.stat().st_size, reverse=True)
        files = [f for f in files if f.suffix not in (".part", ".ytdl")]
        if not files:
            if reject_reason:
                raise RuntimeError(reject_reason)
            raise RuntimeError("Video gagal diunduh atau melebihi batas ukuran/durasi yang diizinkan.")
        src_file = files[0]
        if src_file.stat().st_size > max_filesize:
            src_file.unlink(missing_ok=True)
            raise RuntimeError(
                f"Ukuran video ({src_file.stat().st_size / (1024 * 1024):.1f} MB) melebihi "
                f"batas maksimum ({int(max_filesize / (1024 * 1024))} MB)."
            )
        return src_file
    except Exception as exc:
        # Batalkan unduhan dan bersihkan file unduhan parsial / sumber secara aman
        for f in out_dir.glob("source.*"):
            try:
                f.unlink(missing_ok=True)
            except OSError:
                pass
        if _is_youtube_bot_error(exc):
            raise RuntimeError(_youtube_bot_error_message(has_cookies=has_cookies)) from exc
        if "requested format is not available" in str(exc).lower():
            js_info = ytdlp_js_runtime_info()
            if not js_info["ok"]:
                raise RuntimeError(
                    "Format video YouTube tidak tersedia karena solver JS yt-dlp belum lengkap "
                    f"(runtime JS: {js_info['runtimes'] or 'kosong'}, yt-dlp-ejs: {js_info['has_ejs']}). "
                    "Pasang deno/node dan yt-dlp[default]."
                ) from exc
        raise
    finally:
        if temp_cookie_file is not None:
            temp_cookie_file.unlink(missing_ok=True)


def _sanitize(suggestions: list[gemini.ClipSuggestion], duration: float, opts: dict) -> list[gemini.ClipSuggestion]:
    """Rapikan waktu dari AI: batasi ke durasi video dan panjang min/maks."""
    result = []
    for s in suggestions:
        start = max(0.0, min(s.start, duration - 1))
        end = max(start + 1, min(s.end, duration))
        if end - start > opts["max_len"]:
            end = start + opts["max_len"]
        if end - start < opts["min_len"]:
            end = min(duration, start + opts["min_len"])
            start = max(0.0, end - opts["min_len"])
        s.start, s.end = round(start, 2), round(end, 2)
        result.append(s)
    return result


def new_clip(job: dict, start: float, end: float, title: str, **extra) -> dict:
    clip = {
        "id": uuid.uuid4().hex[:8], "title": title, "start": start, "end": end,
        "hook": "", "reason": "", "score": None, "hashtags": [], "captions": [], "ai_captions": [],
        "status": "pending", "progress": 0.0, "error": None, "file": None, "srt": None, "vtt": None,
        "version": 0, "stage": "Menunggu antrean...",
    }
    clip.update(extra)
    job["clips"].append(clip)
    return clip


class ClipProgress:
    """Progres satu klip yang terdiri dari beberapa tahap berbobot (wajah, subtitle, render)."""

    def __init__(self, job: dict, clip: dict, stages: dict[str, tuple[str, float]]) -> None:
        self.job, self.clip, self.loop = job, clip, asyncio.get_running_loop()
        total = sum(w for _, w in stages.values())
        self.stages, acc = {}, 0.0
        for name, (label, w) in stages.items():
            self.stages[name] = (label, acc / total, w / total)
            acc += w

    async def set(self, name: str, p: float) -> None:
        label, base, weight = self.stages[name]
        await store.progress(self.job, base + p * weight, stage=label, clip_id=self.clip["id"])

    def threadsafe(self, name: str) -> Callable[[float], None]:
        return lambda p: asyncio.run_coroutine_threadsafe(self.set(name, p), self.loop) and None


async def _face_crop(job: dict, clip: dict, src: Path, clips_dir: Path, prog: ClipProgress) -> tuple | None:
    """Untuk tata letak "face": lacak wajah lalu siapkan crop yang bergerak mengikuti pembicara."""
    meta = job["meta"]
    cw, ch = media.crop_size(meta["width"], meta["height"], job["options"]["aspect"])
    timeout_sec = float(security.execution_timeout_seconds())
    try:
        result = await asyncio.wait_for(
            asyncio.to_thread(
                facetrack.track, src, clip["start"], clip["end"], meta["width"], meta["height"],
                cw / meta["width"], ch / meta["height"], prog.threadsafe("face"),
            ),
            timeout=timeout_sec,
        )
    except TimeoutError:
        await store.log(job, f"⚠️ Deteksi wajah untuk “{clip['title']}” melebihi batas waktu.")
        return None
    st = result["stats"]
    await store.log(job, f"👤 “{clip['title']}”: wajah terlihat di {st['coverage']:.0%} frame, "
                         f"{st['people']} orang, {st['cuts']} perpindahan kamera.")
    cmd = clips_dir / f"clip_{clip['id']}.cmd"
    x0, y0 = facetrack.write_sendcmd(result["keys"], clip["end"] - clip["start"],
                                     meta["width"], meta["height"], cw, ch, cmd)
    return cmd.name, cw, ch, x0, y0


def _wants_face(job: dict) -> bool:
    opts, meta = job["options"], job["meta"]
    size = media.crop_size(meta["width"], meta["height"], opts["aspect"])
    return (opts["layout"] == "face" and size is not None
            and size != (meta["width"], meta["height"]) and facetrack.available())


async def _words(job: dict, clip: dict, src: Path, clips_dir: Path, prog: ClipProgress) -> list[dict] | None:
    """Kata bertimestamp dari Whisper lokal, atau None kalau gagal (lalu dipakai perkiraan Gemini)."""
    clip.setdefault("ai_captions", clip.get("captions") or [])
    if not transcribe.model_downloaded_or_loading():
        await store.log(job, f"⬇️ Mengunduh model Whisper “{transcribe.model_name()}” (sekali saja)…")
        clip["stage"] = f"Mengunduh model Whisper ({transcribe.model_name()})…"
        await store.publish(job)
    timeout_sec = float(security.execution_timeout_seconds())
    try:
        return await asyncio.wait_for(
            asyncio.to_thread(transcribe.words_for_clip, src, clip, clips_dir, prog.threadsafe("subs")),
            timeout=timeout_sec,
        )
    except TimeoutError:
        await store.log(job, f"⚠️ Transkripsi lokal untuk “{clip['title']}” melebihi batas waktu. Memakai waktu perkiraan dari Gemini.")
        return None
    except Exception as e:  # noqa: BLE001
        await store.log(job, f"⚠️ Transkripsi lokal gagal ({e}). Memakai waktu perkiraan dari Gemini.")
        return None


async def _bumper_spec(role: str, bumper_id: str | None) -> dict | None:
    """Bumper siap pakai. Untuk bumper berupa video, durasi & ada/tidaknya audio dibaca dari filenya."""
    spec = branding.bumper_for(role, bumper_id)
    if not spec:
        return None
    if spec["is_video"]:
        info = await media.probe(spec["path"])
        return {**spec, "duration": info["duration"], "has_audio": info["has_audio"]}
    return {**spec, "has_audio": False}


async def render(job: dict, clip: dict) -> None:
    opts = job["options"]
    clip.update(status="queued", progress=0.0, error=None, stage="Menunggu antrean...")
    await store.publish(job)
    async with render_lock:
        clip["status"] = "rendering"
        clip["stage"] = "Merender…"
        await store.publish(job)
        timeout_sec = float(security.execution_timeout_seconds())
        try:
            async with asyncio.timeout(timeout_sec):
                clips_dir = store.dir(job["id"]) / "clips"
                base = f"clip_{clip['id']}"
                src = store.dir(job["id"]) / job["source"]
                out = clips_dir / f"{base}.mp4"
                srt_path, vtt_path, ass_path = clips_dir / f"{base}.srt", clips_dir / f"{base}.vtt", clips_dir / f"{base}.ass"
                srt_path.unlink(missing_ok=True)
                vtt_path.unlink(missing_ok=True)
                ass_path.unlink(missing_ok=True)
                meta = job["meta"]
                if "fps" not in meta:  # proyek lama
                    meta.update(await media.probe(src))
                duration = clip["end"] - clip["start"]

                face = _wants_face(job)
                subs = bool(opts.get("subtitles")) and meta["has_audio"]
                trim = bool(opts.get("remove_silence")) and meta["has_audio"]
                stages = {}
                if face:
                    stages["face"] = ("Mendeteksi wajah…", 0.3)
                if subs:
                    stages["subs"] = ("Menyelaraskan subtitle…", 0.35)
                stages["render"] = ("Merender…", 0.5)
                prog = ClipProgress(job, clip, stages)

                face_crop = await _face_crop(job, clip, src, clips_dir, prog) if face else None
                words = await _words(job, clip, src, clips_dir, prog) if subs else None

                # Jeda diam dibuang: pakai celah antar kata kalau ada, kalau tidak dari energi audio.
                segments = None
                if trim:
                    audio = None if words else await asyncio.to_thread(
                        silence.load_clip_audio, src, clip["start"], clip["end"])
                    segments = media.snap_segments(
                        silence.keep_segments(duration, words, clip["start"], audio), meta["fps"])
                out_duration = sum(e - s for s, e in segments) if segments else duration
                if segments:
                    await store.log(job, f"✂️ “{clip['title']}”: {len(segments) - 1} jeda dibuang, "
                                         f"{duration:.1f} → {out_duration:.1f} dtk.")

                captions = []
                if subs:
                    if words is not None:
                        captions = transcribe.build_captions(silence.remap_items(words, segments, clip["start"]))
                        await store.log(job, f"💬 “{clip['title']}”: {len(captions)} baris subtitle diselaraskan dengan suara.")
                    else:
                        captions = silence.remap_items(clip["ai_captions"], segments, clip["start"])
                clip["captions"] = captions
                has_srt = subs and media.write_srt(captions, srt_path)
                has_vtt = subs and media.write_vtt(captions, vtt_path)

                width, height = media.output_size(meta["width"], meta["height"], opts["aspect"])
                title = clip["title"] if opts.get("show_title") else None
                has_ass = media.write_ass(ass_path, width, height, out_duration, title, captions)

                logo = branding.logo_for(opts.get("logo_id"))
                intro = await _bumper_spec("intro", opts.get("intro_id"))
                outro = await _bumper_spec("outro", opts.get("outro_id"))
                await media.render_clip(
                    src, out, clip["start"], clip["end"], opts["aspect"], opts["layout"],
                    meta["has_audio"], meta["fps"], ass_path if has_ass else None,
                    lambda p: prog.set("render", p), face_crop, segments,
                    (width, height), logo, intro, outro,
                )
                extras = [x for x, on in (("logo", logo), ("bumper pembuka", intro), ("penutup", outro)) if on]
                if extras:
                    await store.log(job, f"🎨 “{clip['title']}”: {' + '.join(extras)} ditempel.")
                clip.update(status="ready", progress=1.0, stage=None, file=f"clips/{out.name}",
                            srt=f"clips/{srt_path.name}" if has_srt else None,
                            vtt=f"clips/{vtt_path.name}" if has_vtt else None,
                            duration_out=round(out_duration, 2), version=clip.get("version", 0) + 1)
                await store.log(job, f"✅ Klip siap: {clip['title']}")
        except TimeoutError:
            timeout_min = security.execution_timeout_minutes()
            clip.update(status="error", error=f"Render melebihi batas waktu ({timeout_min} menit).", stage=None)
            await store.log(job, f"❌ Gagal render “{clip['title']}”: melebihi batas waktu ({timeout_min} menit).")
        except Exception as e:  # noqa: BLE001
            clip.update(status="error", error=str(e), stage=None)
            await store.log(job, f"❌ Gagal render “{clip['title']}”: {e}")
    await store.publish(job)


def target_channels(job: dict) -> list[str]:
    """Channel tujuan yang dipilih sebelum render (dipakai sebagai isian awal saat posting)."""
    return list(job["options"].get("channels") or [])


async def publish(job: dict, clip: dict, channels: list[dict], text: str, mode: str,
                  due_at: str | None, media_context: dict | None = None) -> None:
    """Unggah klip ke hosting publik (sekali per versi klip), lalu buat post di tiap channel Buffer."""
    loop = asyncio.get_running_loop()
    state = {"status": "uploading", "progress": 0.0, "error": None, "results": [],
             "mode": mode, "due_at": due_at, "started_at": time.time()}
    clip["publish"] = state
    await store.publish(job)
    try:
        media_ctx = media_context or {"provider": "default", "credentials": {}}
        target_provider = media_ctx.get("provider") or "default"
        hosted = clip.get("hosted") or {}
        if hosted.get("version") != clip["version"] or hosted.get("provider") != target_provider:
            await store.log(job, f"Mengunggah “{clip['title']}” ke {target_provider}…")

            def on_progress(p: float) -> None:
                state["progress"] = p
                asyncio.run_coroutine_threadsafe(
                    store.progress(job, p, stage="Mengunggah video…", clip_id=clip["id"]), loop)

            url = await asyncio.to_thread(
                mediahost.upload_context, store.dir(job["id"]) / clip["file"],
                f"{job['id']}-{clip['id']}-v{clip['version']}", on_progress,
                target_provider, media_ctx.get("credentials") or {})
            clip["hosted"] = {"version": clip["version"], "provider": target_provider, "url": url}
        state["status"] = "posting"
        await store.publish(job)

        title = clip["title"]
        for ch in channels:
            label = ch.get("displayName") or ch["name"]
            try:
                post = await asyncio.to_thread(
                    buffer.create_video_post, ch, text, clip["hosted"]["url"], title, mode, due_at)
                state["results"].append({"channel_id": ch["id"], "channel": label, "service": ch["service"],
                                         "account_id": ch.get("account_id"), "account": ch.get("account"),
                                         "ok": True, "post_id": post["id"], "status": post.get("status"),
                                         "due_at": post.get("dueAt"), "link": post.get("externalLink")})
                await store.log(job, f"📤 “{title}” → {ch['service']} ({label}"
                                     + (f", akun {ch['account']}" if ch.get("account") else "")
                                     + f"): {post.get('status', 'terkirim')}")
            except Exception as e:  # noqa: BLE001
                state["results"].append({"channel_id": ch["id"], "channel": label, "service": ch["service"],
                                         "account_id": ch.get("account_id"), "account": ch.get("account"),
                                         "ok": False, "error": str(e)})
                await store.log(job, f"❌ “{title}” → {ch['service']} ({label}): {e}")
            await store.publish(job)
        state["status"] = "done" if any(r["ok"] for r in state["results"]) else "error"
        if state["status"] == "error":
            state["error"] = "Tidak ada channel yang berhasil."
    except Exception as e:  # noqa: BLE001
        state.update(status="error", error=str(e))
        await store.log(job, f"❌ Gagal posting “{clip['title']}”: {e}")
    await store.publish(job)


async def prepare_source(job: dict, upload_path: Path | None, url: str | None) -> tuple[Path, dict]:
    """Siapkan file sumber (unduh kalau perlu) lalu baca metadatanya. Dipakai mode web & CLI."""
    if url:
        security.validate_video_url(url)
        await store.update(job, status="downloading", stage="Mengunduh video…", progress=0)
        await store.log(job, f"Mengunduh dari {url}")
        src = await asyncio.to_thread(_download, job, url, asyncio.get_running_loop())
    else:
        assert upload_path
        src = upload_path
    meta = await media.probe(src)
    max_duration = security.max_duration_seconds()
    if meta.get("duration", 0) > max_duration:
        src.unlink(missing_ok=True)
        dur_min = int(meta["duration"] // 60)
        dur_sec = int(meta["duration"] % 60)
        max_min = int(max_duration // 60)
        raise RuntimeError(
            f"Durasi video ({dur_min} menit {dur_sec} detik) melebihi batas maksimum ({max_min} menit)."
        )
    job.update(source=src.name, meta=meta)
    await store.log(job, f"Video: {meta['width']}x{meta['height']}, {meta['duration']:.0f} detik"
                         + ("" if meta["has_audio"] else " (tanpa audio)"))
    await ensure_thumbnail(job, src, meta)
    await store.publish(job)
    return src, meta


THUMBNAIL_NAME = "thumbnail.png"


async def ensure_thumbnail(job: dict, src: Path, meta: dict) -> None:
    """Buat sampul galeri sekali per proyek; kegagalan tidak menghentikan pipeline."""
    dst = store.dir(job["id"]) / THUMBNAIL_NAME
    if job.get("thumbnail") and dst.exists():
        return
    if dst.exists() or await media.make_thumbnail(src, dst, float(meta.get("duration") or 0),
                                                  bool(meta.get("width"))):
        job["thumbnail"] = THUMBNAIL_NAME


async def record_usage(job: dict, usage: dict) -> None:
    entry = pricing.with_cost(usage)
    job.setdefault("usage", []).append(entry)
    usd = entry["cost_usd"]
    rate = pricing.usd_idr()
    money = ("gratis (tier Free)" if entry["tier"] == "free" else "harga model belum diatur" if usd is None
             else f"≈ ${usd:.4f}" + (f" (Rp{usd * rate:,.0f})".replace(",", ".") if rate else ""))
    label = analysis.PROVIDERS.get(entry.get("provider", "gemini"), {}).get("label", "AI")
    await store.log(job, f"🤖 Token {label} ({entry['model']}): {entry['prompt_tokens']:,} input + "
                         f"{entry['output_tokens'] + entry['thoughts_tokens']:,} output — {money}".replace(",", "."))
    await store.publish(job)


def _format_ai_error(exc: Exception) -> str:
    if isinstance(exc, genai_errors.APIError):
        return f"Gemini API ({exc.code}): {exc.message}"
    return str(exc)


def _format_retry_wait(seconds: float) -> str:
    if seconds < 60:
        return f"{int(round(seconds))} detik"
    mins = seconds / 60.0
    return f"{int(mins)} menit" if mins.is_integer() else f"{mins:.1f} menit"


async def _sleep_while_job_active(job_id: str, delay_seconds: float) -> bool:
    remaining = delay_seconds
    while remaining > 0:
        if job_id not in store.jobs:
            return False
        step = min(5.0, remaining)
        await asyncio.sleep(step)
        remaining -= step
    return job_id in store.jobs


def find_existing_source(job: dict) -> Path | None:
    """Locate an already-downloaded or uploaded source video on disk for this job."""
    job_dir = store.dir(job["id"])
    source_name = job.get("source")
    if source_name:
        candidate = job_dir / str(source_name)
        if candidate.is_file() and candidate.stat().st_size > 0:
            return candidate
    files = sorted(job_dir.glob("source.*"), key=lambda p: p.stat().st_size, reverse=True)
    for f in files:
        if f.suffix not in (".part", ".ytdl") and f.is_file() and f.stat().st_size > 0:
            return f
    return None


def infer_resume_stage(job: dict) -> str:
    """Return the pipeline stage to resume from: 'render', 'analyze', or 'download'."""
    src = find_existing_source(job)
    has_meta = isinstance(job.get("meta"), dict) and bool(job["meta"].get("duration"))
    if src is not None and has_meta:
        if job.get("clips"):
            return "render"
        return "analyze"
    return "download"


def _cleanup_temp_analysis_files(job_id: str) -> None:
    job_dir = store.dir(job_id)
    (job_dir / "proxy.mp4").unlink(missing_ok=True)
    shutil.rmtree(job_dir / "frames", ignore_errors=True)


async def run(
    job: dict,
    upload_path: Path | None,
    url: str | None,
    *,
    existing_src: Path | None = None,
    existing_meta: dict | None = None,
) -> None:
    loop = asyncio.get_running_loop()
    opts = job["options"]
    await store.log(job, "Masuk antrean.")

    max_retries = ai_high_demand_max_retries()
    attempt = 0
    src: Path | None = existing_src
    meta: dict | None = existing_meta
    proxy: Path | None = None
    words: list[dict] | None = None
    frames: list[tuple[float, bytes]] | None = None

    while True:
        retry_delay: float | None = None
        retry_reason = ""
        provider_label = "AI"
        async with pipeline_lock:
            if job["id"] not in store.jobs:
                job.pop("_ai_context", None)
                return

            uploaded = None
            key = ""
            stage_timeout = float(security.execution_timeout_seconds())
            timeout_min = security.execution_timeout_minutes()
            ai_stage_timeout = float(security.ai_timeout_seconds())
            ai_timeout_min = security.ai_timeout_minutes()
            try:
                # 1. Sumber video (lewati jika sudah disiapkan sebelum antrean ulang)
                if src is None or meta is None:
                    await store.update(job, status="preparing", stage="Menyiapkan video…", progress=0)
                    src, meta = await asyncio.wait_for(
                        prepare_source(job, upload_path, url),
                        timeout=stage_timeout,
                    )
                elif not job.get("thumbnail"):
                    # Proyek lama (dibuat sebelum ada sampul) mendapat sampul saat dilanjutkan.
                    await ensure_thumbnail(job, src, meta)

                # Sumber sudah siap: klip manual bisa dibuat walau langkah AI gagal.
                context = job.get("_ai_context") or {}
                provider = context.get("provider") or analysis.provider()
                key = context.get("key") or analysis.api_key(provider)
                model = context.get("model") or analysis.model_name(provider)
                label = analysis.PROVIDERS[provider]["label"]
                provider_label = label

                async def _update_state(msg: str) -> None:
                    await store.progress(job, float(job.get("progress") or 0.0), msg)

                def on_state(msg: str) -> None:
                    asyncio.run_coroutine_threadsafe(_update_state(msg), loop)

                def on_upload_progress(p: float) -> None:
                    asyncio.run_coroutine_threadsafe(store.progress(job, p), loop)

                if analysis.needs_transcript(provider):
                    # Claude & ChatGPT tidak bisa menonton video: pakai transkrip lokal + beberapa frame.
                    if words is None:
                        await store.update(job, status="preparing", stage="Membuat transkrip video…", progress=0)
                        await store.log(job, f"{label} memakai transkrip lokal (Whisper {transcribe.model_name()}); "
                                             "untuk video panjang ini butuh waktu.")
                        words = await asyncio.wait_for(
                            asyncio.to_thread(
                                transcribe.source_words, src, meta["duration"], store.dir(job["id"]),
                                lambda p: asyncio.run_coroutine_threadsafe(
                                    store.progress(job, p, "Membuat transkrip video…"), loop) and None),
                            timeout=ai_stage_timeout,
                        )
                        if not words:
                            raise RuntimeError("Transkrip kosong: video ini tidak ada suaranya, "
                                               f"jadi {label} tidak bisa memilih momen. Pakai Gemini atau buat klip manual.")
                    if frames is None:
                        frames = await asyncio.wait_for(
                            asyncio.to_thread(
                                analysis.sample_frames, src, meta["duration"], store.dir(job["id"])),
                            timeout=stage_timeout,
                        )
                        await store.log(job, f"Transkrip {len(words)} kata + {len(frames)} frame siap untuk {label}.")
                    analyze_stage = f"AI ({model}) sedang membaca transkrip & memilih momen…"
                    analyze_start_progress = 0.15
                    await store.update(job, status="analyzing", stage=analyze_stage, progress=analyze_start_progress)
                    analyze_args = (None, opts, meta["duration"], words, frames, on_state)
                else:
                    # 2. Proxy kecil untuk analisis AI (lewati pembuatan proxy jika sudah ada di disk)
                    if proxy is None or not proxy.exists():
                        await store.update(job, status="preparing", stage="Menyiapkan video untuk AI…", progress=0)
                        proxy = store.dir(job["id"]) / "proxy.mp4"
                        await asyncio.wait_for(
                            media.make_proxy(src, proxy, meta["duration"],
                                             lambda p: store.progress(job, p, "Menyiapkan video untuk AI…")),
                            timeout=stage_timeout,
                        )
                        await store.log(job, f"Proxy siap ({proxy.stat().st_size / 1e6:.1f} MB).")

                    # 3. Upload + analisis Gemini
                    await store.update(job, status="analyzing", stage="Mengunggah ke Gemini…", progress=0.05)
                    uploaded = await asyncio.wait_for(
                        asyncio.to_thread(gemini.upload_video, key, proxy, on_state, on_upload_progress),
                        timeout=ai_stage_timeout,
                    )
                    await store.log(job, f"Video diterima Gemini. Menganalisis dengan {model}…")
                    analyze_stage = f"AI ({model}) sedang menonton & memilih momen…"
                    analyze_start_progress = 0.40
                    await store.update(job, stage=analyze_stage, progress=analyze_start_progress)
                    analyze_args = (uploaded, opts, meta["duration"], None, None, on_state)

                async def _analyze_progress_heartbeat() -> None:
                    started_at = time.monotonic()
                    est_sec = max(20.0, min(180.0, float(meta.get("duration") or 60.0) * 0.25))
                    while True:
                        await asyncio.sleep(ANALYZE_PROGRESS_INTERVAL)
                        elapsed = time.monotonic() - started_at
                        pct = analyze_start_progress + (0.95 - analyze_start_progress) * (1.0 - math.exp(-elapsed / est_sec))
                        await store.progress(job, round(min(0.95, pct), 3), analyze_stage)

                heartbeat_task = asyncio.create_task(_analyze_progress_heartbeat())
                try:
                    result, usage = await asyncio.wait_for(
                        asyncio.to_thread(
                            analysis.analyze, *analyze_args, provider_name=provider,
                            api_key_value=key, model=model),
                        timeout=ai_stage_timeout,
                    )
                    await store.progress(job, 1.0, analyze_stage)
                except analysis.AnalysisError as e:
                    await record_usage(job, e.usage)
                    raise
                finally:
                    heartbeat_task.cancel()
                    try:
                        await heartbeat_task
                    except asyncio.CancelledError:
                        pass
                await record_usage(job, usage)
                suggestions = _sanitize(result.clips, meta["duration"], opts)
                if not suggestions:
                    raise RuntimeError("AI tidak menemukan momen yang cocok. Coba ubah instruksi atau durasi klip.")
                job["summary"] = result.summary
                ai_clips = [
                    new_clip(job, s.start, s.end, s.title, hook=s.hook, reason=s.reason, score=s.score,
                             hashtags=s.hashtags, ai_captions=[c.model_dump() for c in s.captions],
                             status="queued", stage="Menunggu antrean...")
                    for s in suggestions
                ]
                await store.log(job, f"AI memilih {len(suggestions)} klip.")

                # 4. Render semua klip (klip muncul satu per satu begitu selesai)
                await store.update(job, status="rendering", stage="Merender klip…", progress=0)
                # Klip manual yang dibuat selama analisis sudah dirender sendiri.
                await asyncio.gather(*(render(job, c) for c in ai_clips))
                ready = sum(c["status"] == "ready" for c in job["clips"])
                await store.update(job, status="done", stage=f"Selesai — {ready} klip siap", progress=1)
                return
            except TimeoutError:
                max_limit = max(timeout_min, ai_timeout_min)
                msg = f"Tahapan proses melebihi batas waktu ({max_limit} menit)."
                await store.log(job, f"❌ {msg}")
                await store.update(job, status="error", error=msg, stage="Gagal")
                return
            except Exception as e:  # noqa: BLE001
                if attempt < max_retries and analysis.is_high_demand_error(e):
                    retry_delay = ai_retry_delay_seconds(attempt)
                    retry_reason = _format_ai_error(e)
                else:
                    msg = _format_ai_error(e)
                    await store.log(job, f"❌ {msg}")
                    await store.update(job, status="error", error=msg, stage="Gagal")
                    return
            finally:
                if uploaded is not None:
                    await asyncio.to_thread(gemini.delete_file, key, uploaded)
                if retry_delay is None:
                    _cleanup_temp_analysis_files(job["id"])
                    job.pop("_ai_context", None)

        # Dilepas dari pipeline_lock supaya antrean job user lain jalan lebih dulu.
        attempt += 1
        wait_label = _format_retry_wait(retry_delay)
        await store.log(
            job,
            f"⏳ {provider_label} sedang mengalami high demand ({retry_reason}). "
            f"Job diantrekan ulang ke paling akhir dan dilanjutkan dalam {wait_label} (percobaan {attempt}/{max_retries}).",
        )
        await store.update(
            job,
            status="queued",
            stage=f"AI sibuk: lanjut otomatis dalam {wait_label} (antrean ulang {attempt}/{max_retries})…",
            progress=0,
            requeued_count=attempt,
        )
        still_exists = await _sleep_while_job_active(job["id"], retry_delay)
        if not still_exists:
            job.pop("_ai_context", None)
            return
        if pipeline_lock.locked():
            await store.update(
                job,
                status="queued",
                stage=f"Menunggu giliran antrean (percobaan ulang {attempt}/{max_retries})…",
                progress=0,
            )
        await store.log(job, f"🔄 Melanjutkan job (percobaan {attempt}/{max_retries}) dari antrean ulang.")


async def resume_or_retry(job: dict) -> None:
    """Resume an interrupted or failed job from its furthest completed stage on disk."""
    if job["id"] not in store.jobs:
        job.pop("_ai_context", None)
        return

    stage = infer_resume_stage(job)
    job["error"] = None

    if stage == "render":
        job_dir = store.dir(job["id"])
        pending_clips = [
            c for c in (job.get("clips") or [])
            if c.get("status") != "ready"
            or not c.get("file")
            or not (job_dir / str(c["file"])).is_file()
        ]
        if pending_clips:
            await store.log(job, f"🔄 Melanjutkan render {len(pending_clips)} klip yang belum selesai.")
            await store.update(job, status="rendering", error=None, stage="Melanjutkan render klip…")
            await asyncio.gather(*(render(job, c) for c in pending_clips))

        clips = job.get("clips") or []
        ready = sum(c.get("status") == "ready" for c in clips)
        failed = [c for c in clips if c.get("status") == "error"]
        if ready == 0 and failed:
            err = failed[0].get("error") or "Gagal merender klip."
            await store.update(job, status="error", error=err, stage="Gagal")
        else:
            _cleanup_temp_analysis_files(job["id"])
            await store.update(job, status="done", error=None, stage=f"Selesai — {ready} klip siap", progress=1)
        job.pop("_ai_context", None)
        return

    src = find_existing_source(job)
    if stage == "analyze" and src is not None:
        await store.log(job, "🔄 Melanjutkan job dari tahap analisis AI (video sumber sudah tersedia).")
        await run(job, src, None, existing_src=src, existing_meta=job["meta"])
        return

    if src is not None:
        await store.log(job, "🔄 Melanjutkan job dari tahap pemeriksaan video.")
        await run(job, src, None)
        return

    if job.get("source_type") == "url":
        raw_url = job.get("source_url") or (
            job.get("name") if str(job.get("name", "")).startswith(("http://", "https://")) else None
        )
        if not raw_url:
            msg = "URL video sumber tidak tersedia untuk diulang."
            await store.log(job, f"❌ {msg}")
            await store.update(job, status="error", error=msg, stage="Gagal")
            job.pop("_ai_context", None)
            return
        await store.log(job, f"🔄 Mengulang pengunduhan video dari {raw_url}")
        await run(job, None, str(raw_url))
        return

    msg = "File video sumber tidak lagi tersedia di disk. Silakan unggah ulang video Anda."
    await store.log(job, f"❌ {msg}")
    await store.update(job, status="error", error=msg, stage="Gagal")
    job.pop("_ai_context", None)
