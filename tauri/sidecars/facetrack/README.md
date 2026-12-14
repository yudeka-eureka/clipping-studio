# clipping-facetrack

Face tracker for Clipping Studio desktop, bundled in every installer except the Intel-Mac one
(MediaPipe publishes no Intel-Mac build). With it, the **Fokus wajah** layout crops each clip
around whoever is talking; without it the app greys that layout out and uses a center crop.

It is a port of `backend/app/facetrack.py` to the **MediaPipe Tasks API** (`FaceDetector` with
BlazeFace full-range + `FaceLandmarker` for lip movement). The legacy `mp.solutions` API that the
web backend uses is no longer shipped by current MediaPipe releases.

## How the app finds it

`ToolResolver` looks in this order: `CLIPPING_STUDIO_FACETRACK` env var, next to the app
executable (bundled via `bundle.externalBin`), `<data dir>/bin/`, then `PATH`. System Doctor runs
`clipping-facetrack --check` and enables the layout only when it answers `{"ok": true, ...}`.

## Protocol

stdout carries JSON lines only (MediaPipe's own logs go to stderr):

```
clipping-facetrack --check
{"ok": true, "mediapipe": "1.3.0"}

clipping-facetrack track --src V --start 15 --end 45 --width 1280 --height 720 \
    --crop-w 0.31875 --crop-h 1.0 --ffmpeg /usr/bin/ffmpeg
{"progress": 0.12}
...
{"result": {"keys": [[0.45, 0.41, false], ...], "stats": {"coverage": 1.0, "people": 1, "cuts": 0}}}
```

One key per 1/5 s: normalized face centre and whether a hard cut starts there. The Rust core turns
it into an ffmpeg `sendcmd` file (`media/facetrack.rs`). Errors: exit code 1 and
`{"ok": false, "error": "..."}`.

Difference from the web version: when a frame has more than one face candidate, each is checked
with the landmarker, and tracks it almost never recognises are dropped. BlazeFace full-range
fires on flag stars and lamps (seen on real footage); without this check those became extra
"people" and caused needless camera cuts.

## Build

```
python -m venv .venv && .venv/bin/pip install -r requirements.txt
.venv/bin/python build.py            # -> ../../src-tauri/binaries/clipping-facetrack-<target-triple>
.venv/bin/python build.py --models-only   # just fetch the models to run from source
```

Models are pinned by SHA-256 in `models.json`. The one-file binary is large (~180 MB on Linux,
mostly OpenCV and MediaPipe). `python tauri/scripts/build_desktop.py` builds it together with the
installers.

## Tests

```
python -m pytest tauri/sidecars/facetrack -q   # planner tests, no MediaPipe needed
```
