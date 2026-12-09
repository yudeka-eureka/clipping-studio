# PyInstaller spec for the clipping-facetrack sidecar (one-file build). Run via build.py.
# -*- mode: python ; coding: utf-8 -*-
from PyInstaller.utils.hooks import collect_data_files, collect_dynamic_libs

datas = [("models/blaze_face_full_range.tflite", "models"), ("models/face_landmarker.task", "models")]
datas += collect_data_files("mediapipe", includes=["**/*.binarypb", "**/*.txt", "**/*.json"])
binaries = collect_dynamic_libs("mediapipe")

a = Analysis(
    ["clipping_facetrack.py"],
    binaries=binaries,
    datas=datas,
    hiddenimports=["mediapipe.tasks.python.vision", "mediapipe.tasks.python.core"],
    excludes=["tkinter", "PyQt5", "PySide6", "IPython", "jax", "torch", "tensorflow", "sounddevice"],
    noarchive=False,
)
pyz = PYZ(a.pure)
exe = EXE(
    pyz,
    a.scripts,
    a.binaries,
    a.datas,
    [],
    name="clipping-facetrack",
    console=True,  # stdout carries the JSON protocol; the app spawns it with CREATE_NO_WINDOW
    strip=False,
    upx=False,
)
