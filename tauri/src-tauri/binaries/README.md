# Sidecar binaries

Release builds bundle helper tools through Tauri `externalBin`. Each file must carry the Rust
target triple of the build machine (`rustc --print host-tuple`). The names are namespaced because
Linux packages install them into `/usr/bin`. For example:

```
binaries/clipping-whisper-x86_64-unknown-linux-gnu        (whisper.cpp's whisper-cli)
binaries/clipping-whisper-aarch64-apple-darwin
binaries/clipping-whisper-x86_64-pc-windows-msvc.exe
binaries/clipping-transcribe-x86_64-unknown-linux-gnu     (the CLI, see ../transcribe)
binaries/clipping-facetrack-x86_64-unknown-linux-gnu      (optional add-on)
```

Build them with:

```
python tauri/scripts/build_whisper.py              # whisper.cpp v1.9.6, static, AVX2 baseline on x86_64
python tauri/scripts/build_transcribe.py           # clipping-transcribe CLI
python tauri/sidecars/facetrack/build.py           # PyInstaller one-file (see its README)
```

CI places them here and merges `tauri.sidecars.conf.json` (whisper + CLI) or
`tauri.sidecars-facetrack.conf.json` (whisper + CLI + face tracking) with `--config`. Local `cargo build`
and `tauri dev` do not need them: the app falls back to tools found on `PATH` (or the
`CLIPPING_STUDIO_*` env overrides, see `src/sys/tools.rs`) and System Doctor reports what is missing.

Binaries are not committed (see `.gitignore`).
