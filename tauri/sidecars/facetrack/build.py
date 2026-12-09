"""Build the clipping-facetrack sidecar as one self-contained executable.

    python build.py                 # models + PyInstaller, copied to src-tauri/binaries/
    python build.py --models-only   # just download/verify the models (for running from source)
    python build.py --target x86_64-pc-windows-msvc

The binary is named `clipping-facetrack-<target-triple>[.exe]`, the naming Tauri's
`bundle.externalBin` expects. Models are pinned by SHA-256 in models.json.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import platform
import shutil
import subprocess
import sys
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
MODELS_DIR = HERE / "models"
BINARIES = HERE.parent.parent / "src-tauri" / "binaries"


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def fetch_models() -> None:
    MODELS_DIR.mkdir(exist_ok=True)
    for name, spec in json.loads((HERE / "models.json").read_text()).items():
        dst = MODELS_DIR / name
        if dst.is_file() and sha256(dst) == spec["sha256"]:
            continue
        print(f"downloading {name}")
        tmp = dst.with_suffix(dst.suffix + ".part")
        with urllib.request.urlopen(spec["url"], timeout=120) as resp, tmp.open("wb") as out:  # noqa: S310
            shutil.copyfileobj(resp, out)
        got = sha256(tmp)
        if got != spec["sha256"]:
            tmp.unlink(missing_ok=True)
            raise SystemExit(f"{name}: sha256 mismatch ({got})")
        tmp.replace(dst)


def host_triple() -> str:
    try:
        out = subprocess.run(["rustc", "-vV"], capture_output=True, text=True, check=True).stdout
        return next(line.split(": ", 1)[1] for line in out.splitlines() if line.startswith("host: "))
    except (OSError, subprocess.CalledProcessError, StopIteration):
        machine = platform.machine().lower().replace("amd64", "x86_64").replace("arm64", "aarch64")
        return {
            "linux": f"{machine}-unknown-linux-gnu",
            "darwin": f"{machine}-apple-darwin",
            "win32": f"{machine}-pc-windows-msvc",
        }[sys.platform]


def build(target: str) -> Path:
    subprocess.run(
        [sys.executable, "-m", "PyInstaller", "--noconfirm", "--clean", str(HERE / "clipping-facetrack.spec")],
        cwd=HERE, check=True,
    )
    exe = ".exe" if "windows" in target else ""
    built = HERE / "dist" / f"clipping-facetrack{exe}"
    BINARIES.mkdir(parents=True, exist_ok=True)
    dst = BINARIES / f"clipping-facetrack-{target}{exe}"
    shutil.copy2(built, dst)
    return dst


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--models-only", action="store_true")
    parser.add_argument("--target", default=None, help="Rust target triple (default: host)")
    args = parser.parse_args()
    fetch_models()
    if args.models_only:
        print(f"models ready in {MODELS_DIR}")
        return
    dst = build(args.target or host_triple())
    check = subprocess.run([str(dst), "--check"], capture_output=True, text=True, timeout=300)
    print(check.stdout.strip())
    if check.returncode != 0:
        raise SystemExit("built sidecar failed its --check")
    print(f"built {dst}")


if __name__ == "__main__":
    main()
