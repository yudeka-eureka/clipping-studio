"""Build the `clipping-transcribe` CLI for bundling as a Tauri sidecar.

    python tauri/scripts/build_transcribe.py                         # host target
    python tauri/scripts/build_transcribe.py --target x86_64-apple-darwin

Output: tauri/src-tauri/binaries/clipping-transcribe-<target-triple>[.exe], next to
clipping-whisper, which the CLI looks for in its own folder once installed.
"""
from __future__ import annotations

import argparse
import shutil
import subprocess
import sys
from pathlib import Path

TAURI = Path(__file__).resolve().parent.parent
CRATE = TAURI / "transcribe"
BINARIES = TAURI / "src-tauri" / "binaries"


def host_triple() -> str:
    out = subprocess.run(["rustc", "-vV"], capture_output=True, text=True, check=True).stdout
    return next(line.split(": ", 1)[1] for line in out.splitlines() if line.startswith("host: "))


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--target", default=None, help="Rust target triple (default: host)")
    args = parser.parse_args()
    target = args.target or host_triple()
    exe = ".exe" if "windows" in target else ""

    cmd = ["cargo", "build", "--release", "--locked", "--target", target, "--manifest-path", str(CRATE / "Cargo.toml")]
    print("+", " ".join(cmd), flush=True)
    subprocess.run(cmd, check=True)

    built = CRATE / "target" / target / "release" / f"clipping-transcribe{exe}"
    if not built.is_file():
        sys.exit(f"{built} was not produced; see the build output above")
    BINARIES.mkdir(parents=True, exist_ok=True)
    dst = BINARIES / f"clipping-transcribe-{target}{exe}"
    shutil.copy2(built, dst)
    if target == host_triple():
        out = subprocess.run([str(dst), "--version"], capture_output=True, text=True)
        if "clipping-transcribe" not in out.stdout:
            sys.exit(f"built clipping-transcribe does not run: {out.stdout}{out.stderr}")
    print(f"built {dst}")


if __name__ == "__main__":
    main()
