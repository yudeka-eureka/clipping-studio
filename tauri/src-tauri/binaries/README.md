# Sidecar binaries

Release builds bundle helper tools through Tauri `externalBin`. Each file must carry the Rust
target triple of the build machine (`rustc --print host-tuple`). The names are namespaced because
Linux packages install them into `/usr/bin`. For example:

```
binaries/clipping-whisper-x86_64-unknown-linux-gnu        (whisper.cpp's whisper-cli)
binaries/clipping-whisper-aarch64-apple-darwin
binaries/clipping-whisper-x86_64-pc-windows-msvc.exe
binaries/clipping-transcribe-x86_64-unknown-linux-gnu     (the CLI, see ../transcribe)
binaries/clipping-facetrack-x86_64-unknown-linux-gnu      (face tracker, MediaPipe)
```

One command builds the missing ones and the installers for this computer (Linux: .AppImage +
.deb, macOS: .app + .dmg, Windows: .exe + .msi):

```
python tauri/scripts/build_desktop.py
```

Or one at a time:

```
python tauri/scripts/build_whisper.py              # whisper.cpp v1.9.6, static, AVX2 baseline on x86_64
python tauri/scripts/build_transcribe.py           # clipping-transcribe CLI
python tauri/sidecars/facetrack/build.py           # PyInstaller one-file (see its README)
```

CI places them here and merges `tauri.sidecars-facetrack.conf.json` (whisper + CLI + face
tracking) with `--config`; only the Intel-Mac build uses `tauri.sidecars.conf.json`, because
MediaPipe has no build for Intel Macs. Local `cargo build`
and `tauri dev` do not need them: the app falls back to tools found on `PATH` (or the
`CLIPPING_STUDIO_*` env overrides, see `src/sys/tools.rs`) and System Doctor reports what is missing.

Binaries are not committed (see `.gitignore`).
