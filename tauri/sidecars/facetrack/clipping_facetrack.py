"""clipping-facetrack: face tracking sidecar for Clipping Studio desktop.

Port of `backend/app/facetrack.py` to the MediaPipe Tasks API (FaceDetector + FaceLandmarker),
because the legacy `mp.solutions` API is gone from current MediaPipe releases.

Steps (same as the web backend):
1. Sample frames (5 fps) from the clip range with ffmpeg.
2. Detect faces (BlazeFace full-range) and link them across frames into per-person tracks.
3. When several people do not fit in one crop, pick who is talking from lip movement
   (FaceLandmarker landmarks 13, 14, 78, 308).
4. Edit like a camera operator: hold shots >= ~1.2 s, switching people is a hard cut, movement
   inside a shot is smoothed with a dead zone.

CLI (stdout is JSON lines only; MediaPipe's own logs go to stderr):
  clipping-facetrack --check
      -> {"ok": true, "mediapipe": "<version>"}
  clipping-facetrack track --src V --start S --end E --width W --height H --crop-w CW --crop-h CH [--ffmpeg PATH]
      -> {"progress": 0.42} ... then {"result": {"keys": [[cx, cy, cut], ...], "stats": {...}}}
Errors: exit code 1 and {"error": "..."}.
"""
from __future__ import annotations

import argparse
import bisect
import json
import math
import os
import subprocess
import sys
import time
from pathlib import Path

os.environ.setdefault("GLOG_minloglevel", "2")
os.environ.setdefault("TF_CPP_MIN_LOG_LEVEL", "3")

SAMPLE_FPS = 5
ANALYSIS_W = 960
MIN_SHOT = int(SAMPLE_FPS * 1.2)  # samples before the camera may switch person
TALK_THRESHOLD = 0.012  # minimum lip activity to count as talking
DEAD_ZONE = 0.025  # small shifts (relative to the video width) are ignored
MIN_CONFIDENCE = 0.6  # Tasks full-range scores flags/lamps around 0.5; real faces score higher
LIP_UP, LIP_LO, CORNER_L, CORNER_R = 13, 14, 78, 308

DETECTOR_MODEL = "blaze_face_full_range.tflite"
LANDMARKER_MODEL = "face_landmarker.task"


def emit(obj: dict) -> None:
    sys.stdout.write(json.dumps(obj, separators=(",", ":")) + "\n")
    sys.stdout.flush()


def models_dir() -> Path:
    env = os.environ.get("CLIPPING_FACETRACK_MODELS")
    if env:
        return Path(env)
    base = Path(getattr(sys, "_MEIPASS", Path(__file__).resolve().parent))
    return base / "models"


def _quiet_absl() -> None:
    try:
        import logging

        from absl import logging as absl_logging

        absl_logging.use_absl_handler()
        absl_logging.set_verbosity(logging.ERROR)
    except ImportError:
        pass


def _create(running_faces: int = 1):
    _quiet_absl()
    import mediapipe as mp
    from mediapipe.tasks.python import BaseOptions, vision

    folder = models_dir()
    det_path, lm_path = folder / DETECTOR_MODEL, folder / LANDMARKER_MODEL
    for p in (det_path, lm_path):
        if not p.is_file():
            raise RuntimeError(f"Model tidak ditemukan: {p}")
    detector = vision.FaceDetector.create_from_options(vision.FaceDetectorOptions(
        base_options=BaseOptions(model_asset_path=str(det_path)),
        running_mode=vision.RunningMode.IMAGE,
        min_detection_confidence=MIN_CONFIDENCE,
    ))
    landmarker = vision.FaceLandmarker.create_from_options(vision.FaceLandmarkerOptions(
        base_options=BaseOptions(model_asset_path=str(lm_path)),
        running_mode=vision.RunningMode.IMAGE,
        num_faces=running_faces,
    ))
    return mp, detector, landmarker


# ---------------- frames ----------------

def _frames(ffmpeg: str, src: str, start: float, dur: float, src_w: int, src_h: int,
            max_seconds: float = 900.0):
    import numpy as np

    h = max(2, int(round(ANALYSIS_W * src_h / src_w / 2)) * 2)
    cmd = [
        ffmpeg, "-hide_banner", "-nostdin", "-loglevel", "error", "-ss", f"{start:.3f}", "-i", src,
        "-t", f"{dur:.3f}", "-vf", f"fps={SAMPLE_FPS},scale={ANALYSIS_W}:{h}",
        "-an", "-pix_fmt", "rgb24", "-f", "rawvideo", "pipe:1",
    ]
    kwargs = {}
    if os.name == "nt":
        kwargs["creationflags"] = 0x08000000  # CREATE_NO_WINDOW
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, **kwargs)
    size = ANALYSIS_W * h * 3
    started = time.monotonic()
    try:
        assert proc.stdout
        while True:
            if time.monotonic() - started > max_seconds:
                raise RuntimeError(f"Ekstraksi frame wajah melebihi batas waktu ({int(max_seconds)} detik).")
            buf = proc.stdout.read(size)
            if len(buf) < size:
                break
            yield np.frombuffer(buf, np.uint8).reshape(h, ANALYSIS_W, 3)
    finally:
        if proc.poll() is None:
            proc.kill()
        proc.wait()


# ---------------- detection ----------------

def _detect_once(mp, detector, frame, x_off: float, x_scale: float) -> list[dict]:
    import numpy as np

    h, w, _ = frame.shape
    image = mp.Image(image_format=mp.ImageFormat.SRGB, data=np.ascontiguousarray(frame))
    faces = []
    for d in detector.detect(image).detections or []:
        b = d.bounding_box
        bw, bh = b.width / w, b.height / h
        cx, cy = (b.origin_x + b.width / 2) / w, (b.origin_y + b.height / 2) / h
        faces.append({
            "cx": min(1.0, max(0.0, x_off + cx * x_scale)),
            "cy": min(1.0, max(0.0, cy)),
            "w": bw * x_scale, "h": bh,
            "score": float(d.categories[0].score) if d.categories else 0.0,
            "mouth": None,
        })
    return faces


def _detect(mp, detector, frame) -> list[dict]:
    """Full frame + two overlapping tiles: small faces in wide video look twice as big in a tile."""
    H, W, _ = frame.shape
    faces = _detect_once(mp, detector, frame, 0.0, 1.0)
    if W / H > 1.2:
        tile = 0.58
        for x0 in (0.0, 1 - tile):
            a, b = int(x0 * W), int((x0 + tile) * W)
            faces += _detect_once(mp, detector, frame[:, a:b], x0, tile)
    return merge_detections(faces)


def merge_detections(faces: list[dict]) -> list[dict]:
    """Drop duplicates from the full frame and the tiles (keep the highest score)."""
    kept: list[dict] = []
    for f in sorted(faces, key=lambda f: -f["score"]):
        if f["w"] < 0.012 or f["h"] < 0.012:
            continue
        if all(math.hypot(f["cx"] - k["cx"], f["cy"] - k["cy"]) > max(f["w"], k["w"]) * 0.6 for k in kept):
            kept.append(f)
    return kept


def _mouth_ratio(mp, landmarker, frame, face: dict) -> float | None:
    """Lip opening / mouth width. Changes quickly while someone talks."""
    import cv2
    import numpy as np

    H, W, _ = frame.shape
    side = max(face["w"] * W, face["h"] * H) * 1.7
    x0, x1 = int(max(0, face["cx"] * W - side / 2)), int(min(W, face["cx"] * W + side / 2))
    y0, y1 = int(max(0, face["cy"] * H - side / 2)), int(min(H, face["cy"] * H + side / 2))
    crop = frame[y0:y1, x0:x1]
    if crop.shape[0] < 24 or crop.shape[1] < 24:
        return None
    if crop.shape[0] < 256:
        k = 256 / crop.shape[0]
        crop = cv2.resize(crop, None, fx=k, fy=k, interpolation=cv2.INTER_LINEAR)
    res = landmarker.detect(mp.Image(image_format=mp.ImageFormat.SRGB, data=np.ascontiguousarray(crop)))
    if not res.face_landmarks:
        return None
    lm = res.face_landmarks[0]
    aspect = crop.shape[0] / crop.shape[1]

    def dist(a: int, b: int) -> float:
        return math.hypot(lm[a].x - lm[b].x, (lm[a].y - lm[b].y) * aspect)

    width = dist(CORNER_L, CORNER_R)
    return dist(LIP_UP, LIP_LO) / width if width > 1e-6 else None


# ---------------- planning (pure; unit tested) ----------------

def _build_tracks(samples: list[list[dict]]) -> list[dict]:
    tracks: list[dict] = []
    for i, faces in enumerate(samples):
        taken: set[int] = set()
        for f in sorted(faces, key=lambda f: -f["w"]):
            best, best_d = None, 0.1 + f["w"]
            for tr in tracks:
                if tr["id"] in taken or i - tr["last"] > SAMPLE_FPS * 2:
                    continue
                d = math.hypot(f["cx"] - tr["cx"], f["cy"] - tr["cy"])
                if d < best_d:
                    best, best_d = tr, d
            if best is None:
                best = {"id": len(tracks), "pts": {}}
                tracks.append(best)
            best.update(cx=f["cx"], cy=f["cy"], last=i)
            best["pts"][i] = f
            taken.add(best["id"])
    # Drop detections that only flash for a moment (unless there is nothing else).
    solid = [t for t in tracks if len(t["pts"]) >= 3]
    # Drop tracks the landmarker almost never recognises as a face (flags, lamps, posters).
    real = [t for t in solid if _looks_like_face(t)]
    return real or solid or tracks


def _looks_like_face(track: dict) -> bool:
    checks = [p["verified"] for p in track["pts"].values() if "verified" in p]
    return len(checks) < 3 or sum(checks) / len(checks) >= 0.2


def _activity(track: dict, i: int) -> float:
    vals = [track["pts"][j]["mouth"] for j in range(i - 4, i + 5)
            if j in track["pts"] and track["pts"][j]["mouth"] is not None]
    if len(vals) < 3:
        return 0.0
    diffs = [abs(b - a) for a, b in zip(vals, vals[1:])]
    return sum(diffs) / len(diffs)


def _nearest(d: dict[int, tuple], i: int) -> tuple:
    keys = sorted(d)
    k = bisect.bisect_left(keys, i)
    cands = [keys[j] for j in (k - 1, k) if 0 <= j < len(keys)]
    return d[min(cands, key=lambda j: abs(j - i))]


def _runs(labels: list) -> list[list]:
    runs: list[list] = []
    for i, lab in enumerate(labels):
        if runs and runs[-1][0] == lab:
            runs[-1][2] = i + 1
        else:
            runs.append([lab, i, i + 1])
    return runs


def plan(samples: list[list[dict]], crop_w_norm: float, crop_h_norm: float) -> dict:
    """Per-sample face detections -> camera path: {"keys": [(cx, cy, cut)], "stats": {...}}."""
    n = len(samples)
    if n == 0:
        return {"keys": [], "stats": {"coverage": 0, "people": 0, "cuts": 0}}

    tracks = _build_tracks(samples)
    by_id = {t["id"]: t for t in tracks}
    group_pos: dict[int, tuple] = {}

    # 1. Per sample: who is framed.
    labels: list = [None] * n
    for i in range(n):
        present = [t for t in tracks if i in t["pts"]]
        if not present:
            continue
        pts = [t["pts"][i] for t in present]
        x0, x1 = min(p["cx"] - p["w"] / 2 for p in pts), max(p["cx"] + p["w"] / 2 for p in pts)
        y0, y1 = min(p["cy"] - p["h"] / 2 for p in pts), max(p["cy"] + p["h"] / 2 for p in pts)
        if x1 - x0 <= crop_w_norm * 0.9 and y1 - y0 <= crop_h_norm * 0.9:
            labels[i] = "group"  # everyone fits in one crop
            group_pos[i] = ((x0 + x1) / 2, (y0 + y1) / 2)
            continue
        talking = max(present, key=lambda t: _activity(t, i))
        if _activity(talking, i) >= TALK_THRESHOLD:
            labels[i] = talking["id"]
        elif i == 0 or labels[i - 1] is None or labels[i - 1] == "group":
            labels[i] = max(present, key=lambda t: t["pts"][i]["w"])["id"]
        # otherwise None -> keep the previous person

    # 2. Fill gaps with the previous decision (or the next one at the start).
    prev = next((lab for lab in labels if lab is not None), None)
    for i in range(n):
        if labels[i] is None:
            labels[i] = prev
        prev = labels[i]

    # 3. Merge shots that are too short into their neighbour so the camera does not jump around.
    for _ in range(3):
        runs = _runs(labels)
        for k, (lab, a, b) in enumerate(runs):
            if b - a < MIN_SHOT and len(runs) > 1:
                repl = runs[k - 1][0] if k > 0 else runs[k + 1][0]
                labels[a:b] = [repl] * (b - a)

    # 4. Target position per sample.
    raw: list[tuple[float, float]] = []
    for i, lab in enumerate(labels):
        if lab is None:
            raw.append((0.5, 0.45))
        elif lab == "group":
            raw.append(_nearest(group_pos, i))
        else:
            pts = by_id[lab]["pts"]
            f = pts.get(i) or pts[min(pts, key=lambda j: abs(j - i))]
            raw.append((f["cx"], f["cy"]))

    # 5. Smooth inside each shot: moving average, the camera stays put while the subject only
    #    sways a little, and follows fully once the subject really moves.
    keys: list[tuple[float, float, bool]] = []
    for lab, a, b in _runs(labels):
        cam: list[float] = []
        moving, still, prev_t = [False, False], [0, 0], [0.0, 0.0]
        for i in range(a, b):
            lo, hi = max(a, i - 3), min(b, i + 4)
            target = [sum(raw[j][ax] for j in range(lo, hi)) / (hi - lo) for ax in (0, 1)]
            if not cam:
                cam, prev_t = target[:], target[:]
            for ax in (0, 1):
                if moving[ax]:
                    cam[ax] = target[ax]
                    still[ax] = still[ax] + 1 if abs(target[ax] - prev_t[ax]) < 0.003 else 0
                    moving[ax] = still[ax] < 3
                elif abs(target[ax] - cam[ax]) > DEAD_ZONE:
                    moving[ax], still[ax] = True, 0
                    cam[ax] += (target[ax] - cam[ax]) * 0.5
            prev_t = target
            keys.append((round(cam[0], 5), round(cam[1], 5), i == a and i > 0))

    stats = {
        "coverage": round(sum(1 for s in samples if s) / n, 4),
        "people": sum(1 for t in tracks if len(t["pts"]) >= SAMPLE_FPS),
        "cuts": sum(1 for k in keys if k[2]),
    }
    return {"keys": keys, "stats": stats}


# ---------------- commands ----------------

def track(args: argparse.Namespace) -> dict:
    mp, detector, landmarker = _create()
    dur = max(0.2, args.end - args.start)
    expected = max(1, int(dur * SAMPLE_FPS))
    samples: list[list[dict]] = []
    last_emit = 0.0
    with detector, landmarker:
        for frame in _frames(args.ffmpeg, args.src, args.start, dur, args.width, args.height):
            faces = _detect(mp, detector, frame)
            spread = (max(f["cx"] + f["w"] / 2 for f in faces) - min(f["cx"] - f["w"] / 2 for f in faces)) if faces else 0
            # With several candidates, read the lips of each: it tells who talks, and a candidate
            # without face landmarks is not a face (BlazeFace sometimes fires on flags or lamps).
            if len(faces) > 1:
                for f in faces:
                    f["mouth"] = _mouth_ratio(mp, landmarker, frame, f)
                    f["verified"] = f["mouth"] is not None
                if spread <= args.crop_w * 0.9:
                    for f in faces:
                        f["mouth"] = None
            samples.append(faces)
            now = time.monotonic()
            if now - last_emit > 0.25:
                emit({"progress": round(min(0.99, len(samples) / expected), 3)})
                last_emit = now
    return plan(samples, args.crop_w, args.crop_h)


def check() -> dict:
    mp, detector, landmarker = _create()
    detector.close()
    landmarker.close()
    return {"ok": True, "mediapipe": getattr(mp, "__version__", "unknown")}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="clipping-facetrack")
    parser.add_argument("--check", action="store_true", help="load the models and report readiness")
    parser.add_argument("--version", action="store_true")
    sub = parser.add_subparsers(dest="cmd")
    t = sub.add_parser("track")
    t.add_argument("--src", required=True)
    t.add_argument("--start", type=float, required=True)
    t.add_argument("--end", type=float, required=True)
    t.add_argument("--width", type=int, required=True)
    t.add_argument("--height", type=int, required=True)
    t.add_argument("--crop-w", type=float, required=True, help="crop width / source width")
    t.add_argument("--crop-h", type=float, required=True, help="crop height / source height")
    t.add_argument("--ffmpeg", default="ffmpeg")
    args = parser.parse_args(argv)
    try:
        if args.version:
            emit({"version": "1.0.0"})
        elif args.check:
            emit(check())
        elif args.cmd == "track":
            if args.width <= 0 or args.height <= 0 or args.end <= args.start:
                raise ValueError("Ukuran video atau rentang klip tidak valid.")
            emit({"result": track(args)})
        else:
            parser.print_help(sys.stderr)
            return 2
        return 0
    except Exception as e:  # noqa: BLE001
        emit({"ok": False, "error": str(e) or e.__class__.__name__})
        return 1


if __name__ == "__main__":
    sys.exit(main())
