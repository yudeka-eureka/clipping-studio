"""Build whisper.cpp's `whisper-cli` for bundling as a Tauri sidecar.

    python tauri/scripts/build_whisper.py                  # host target, CPU build
    python tauri/scripts/build_whisper.py --target aarch64-apple-darwin
    python tauri/scripts/build_whisper.py --vulkan         # GPU (Vulkan SDK must be installed)

Output: tauri/src-tauri/binaries/clipping-whisper-<target-triple>[.exe], the naming Tauri's
`bundle.externalBin` expects. Static build (no shared ggml libraries to ship next to it).
Needs git, cmake and a C++ compiler; Ninja is used when available.
"""
from __future__ import annotations

import argparse
import shutil
import subprocess
import sys
from pathlib import Path

VERSION = "v1.9.6"
REPO = "https://github.com/ggml-org/whisper.cpp"
TAURI = Path(__file__).resolve().parent.parent
BINARIES = TAURI / "src-tauri" / "binaries"
WORK = TAURI / "src-tauri" / "target" / "whisper.cpp"


def host_triple() -> str:
    out = subprocess.run(["rustc", "-vV"], capture_output=True, text=True, check=True).stdout
    return next(line.split(": ", 1)[1] for line in out.splitlines() if line.startswith("host: "))


def run(cmd: list[str], cwd: Path | None = None) -> None:
    print("+", " ".join(cmd), flush=True)
    subprocess.run(cmd, cwd=cwd, check=True)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--target", default=None, help="Rust target triple (default: host)")
    parser.add_argument("--vulkan", action="store_true", help="enable the Vulkan GPU backend")
    args = parser.parse_args()
    target = args.target or host_triple()

    src = WORK / VERSION
    if not (src / "CMakeLists.txt").is_file():
        src.parent.mkdir(parents=True, exist_ok=True)
        run(["git", "clone", "--depth", "1", "--branch", VERSION, REPO, str(src)])

    build = src / f"build-{target}"
    cfg = [
        "cmake", "-B", str(build), "-S", str(src),
        "-DCMAKE_BUILD_TYPE=Release",
        "-DBUILD_SHARED_LIBS=OFF",
        "-DWHISPER_BUILD_TESTS=OFF",
        "-DWHISPER_BUILD_SERVER=OFF",
        "-DWHISPER_SDL2=OFF",
        # Portable CPU code: the binary must run on users' machines, not just the build host.
        "-DGGML_NATIVE=OFF",
        # ggml's own thread pool instead of OpenMP: no libgomp (Linux) or vcomp140.dll (Windows)
        # to ship next to the sidecar.
        "-DGGML_OPENMP=OFF",
    ]
    if target.startswith("x86_64"):
        # AVX2 baseline (Intel Haswell / AMD Zen and newer, 2013+): several times faster than the
        # generic build. Older CPUs would crash with "illegal instruction".
        cfg += ["-DGGML_AVX=ON", "-DGGML_AVX2=ON", "-DGGML_FMA=ON", "-DGGML_F16C=ON"]
    if shutil.which("ninja"):
        cfg += ["-G", "Ninja"]
    if args.vulkan:
        cfg.append("-DGGML_VULKAN=ON")
    if target == "aarch64-apple-darwin":
        cfg.append("-DCMAKE_OSX_ARCHITECTURES=arm64")
    elif target == "x86_64-apple-darwin":
        cfg.append("-DCMAKE_OSX_ARCHITECTURES=x86_64")
    if "apple-darwin" in target:
        cfg.append("-DCMAKE_OSX_DEPLOYMENT_TARGET=11.0")
    if "windows" in target:
        # Static MSVC runtime, so users need no VC++ redistributable for the sidecar.
        cfg.append("-DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded")
    run(cfg)
    run(["cmake", "--build", str(build), "--config", "Release", "-j", "--target", "whisper-cli"])

    exe = ".exe" if "windows" in target else ""
    candidates = [build / "bin" / f"whisper-cli{exe}", build / "bin" / "Release" / f"whisper-cli{exe}"]
    built = next((c for c in candidates if c.is_file()), None)
    if built is None:
        sys.exit("whisper-cli was not produced; see the build output above")
    BINARIES.mkdir(parents=True, exist_ok=True)
    dst = BINARIES / f"clipping-whisper-{target}{exe}"
    shutil.copy2(built, dst)
    if target == host_triple():
        out = subprocess.run([str(dst), "--help"], capture_output=True, text=True)
        if "--output-json-full" not in (out.stdout + out.stderr):
            sys.exit("built whisper-cli does not look right (no --output-json-full in --help)")
    else:
        print(f"cross build for {target}: skipping the --help check")
    print(f"built {dst}")


if __name__ == "__main__":
    main()
