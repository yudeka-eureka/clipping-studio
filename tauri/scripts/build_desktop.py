"""Build the desktop installers for this computer in one go, sidecars included.

    python tauri/scripts/build_desktop.py                  # Linux: .AppImage + .deb
    python tauri/scripts/build_desktop.py --bundles appimage
    python tauri/scripts/build_desktop.py --rebuild        # rebuild sidecars that already exist

macOS gives .app + .dmg, Windows .exe (NSIS) + .msi. Installers for the other systems come from
CI (.github/workflows/desktop.yml): a Linux machine cannot build the .dmg or the Windows .exe.

Sidecars land in src-tauri/binaries/ (see its README): whisper-cli, the clipping-transcribe CLI,
and the face tracker. The face tracker needs MediaPipe + PyInstaller; they go into
sidecars/facetrack/.venv the first time (about 300 MB, git-ignored). Intel Macs get no face
tracker because MediaPipe publishes no build for them.
"""
from __future__ import annotations

import argparse
import os
import platform
import shutil
import subprocess
import sys
import venv
from pathlib import Path

TAURI = Path(__file__).resolve().parent.parent
SCRIPTS = TAURI / "scripts"
FACETRACK = TAURI / "sidecars" / "facetrack"
BINARIES = TAURI / "src-tauri" / "binaries"

DEFAULT_BUNDLES = {"linux": "appimage,deb", "darwin": "app,dmg", "win32": "nsis,msi"}


def host_triple() -> str:
    out = subprocess.run(["rustc", "-vV"], capture_output=True, text=True, check=True).stdout
    return next(line.split(": ", 1)[1] for line in out.splitlines() if line.startswith("host: "))


def sidecar(name: str, target: str) -> Path:
    exe = ".exe" if "windows" in target else ""
    return BINARIES / f"{name}-{target}{exe}"


def run(cmd: list[str], **kwargs) -> None:
    print("+", " ".join(str(c) for c in cmd), flush=True)
    subprocess.run(cmd, check=True, **kwargs)


def facetrack_python() -> Path:
    """The venv's Python with MediaPipe + PyInstaller, created on first use."""
    env_dir = FACETRACK / ".venv"
    python = env_dir / ("Scripts/python.exe" if os.name == "nt" else "bin/python")
    if not python.is_file():
        print(f"creating {env_dir} for the face-tracker build", flush=True)
        venv.create(env_dir, with_pip=True)
    probe = subprocess.run([str(python), "-c", "import mediapipe, PyInstaller"], capture_output=True)
    if probe.returncode != 0:
        run([str(python), "-m", "pip", "install", "-r", str(FACETRACK / "requirements.txt")])
    return python


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--bundles", default=DEFAULT_BUNDLES.get(sys.platform), help="Tauri bundle types")
    parser.add_argument("--rebuild", action="store_true", help="rebuild sidecars that already exist")
    args = parser.parse_args()

    target = host_triple()
    with_facetrack = target != "x86_64-apple-darwin"

    if args.rebuild or not sidecar("clipping-whisper", target).is_file():
        run([sys.executable, str(SCRIPTS / "build_whisper.py"), "--target", target])
    if args.rebuild or not sidecar("clipping-transcribe", target).is_file():
        run([sys.executable, str(SCRIPTS / "build_transcribe.py"), "--target", target])
    if with_facetrack and (args.rebuild or not sidecar("clipping-facetrack", target).is_file()):
        run([str(facetrack_python()), str(FACETRACK / "build.py"), "--target", target])

    config = "tauri.sidecars-facetrack.conf.json" if with_facetrack else "tauri.sidecars.conf.json"
    npx = shutil.which("npx") or "npx"
    if not (TAURI / "node_modules" / "@tauri-apps" / "cli").is_dir():
        run([npx, "--yes", "pnpm@10", "install", "--frozen-lockfile"], cwd=TAURI)
    cmd = [npx, "tauri", "build", "--config", f"src-tauri/{config}"]
    if args.bundles:
        cmd += ["--bundles", args.bundles]
    env = dict(os.environ)
    # linuxdeploy's bundled `strip` is older than the libraries on rolling distros (Arch,
    # CachyOS, Fedora) and fails on them; unstripped libraries only make the AppImage larger.
    if sys.platform == "linux" and "appimage" in (args.bundles or ""):
        env.setdefault("NO_STRIP", "true")
    run(cmd, cwd=TAURI, env=env)

    bundle_dir = TAURI / "src-tauri" / "target" / "release" / "bundle"
    print(f"\ninstallers in {bundle_dir}:")
    for path in sorted(bundle_dir.glob("*/*")):
        if path.suffix.lower() in {".appimage", ".deb", ".rpm", ".dmg", ".exe", ".msi"}:
            print(f"  {path.relative_to(bundle_dir)}  ({path.stat().st_size / 1e6:.0f} MB)")
    print(f"built on {platform.system()} {platform.machine()} for {target}")


if __name__ == "__main__":
    main()
