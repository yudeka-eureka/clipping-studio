"""Planner tests (no MediaPipe needed): python -m pytest tauri/sidecars/facetrack -q"""
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import clipping_facetrack as ft  # noqa: E402


def face(cx, cy=0.4, w=0.1, mouth=None, score=0.9):
    return {"cx": cx, "cy": cy, "w": w, "h": w * 1.6, "score": score, "mouth": mouth}


def test_empty_and_single_speaker():
    assert ft.plan([], 0.3, 1.0) == {"keys": [], "stats": {"coverage": 0, "people": 0, "cuts": 0}}
    samples = [[face(0.62)] for _ in range(20)]
    out = ft.plan(samples, 0.3, 1.0)
    assert len(out["keys"]) == 20
    assert all(abs(k[0] - 0.62) < 1e-6 for k in out["keys"])
    assert out["stats"] == {"coverage": 1.0, "people": 1, "cuts": 0}


def test_flashing_false_positive_is_ignored():
    samples = [[face(0.5)] for _ in range(20)]
    samples[7] = [face(0.5), face(0.05, w=0.03)]
    out = ft.plan(samples, 0.3, 1.0)
    assert all(abs(k[0] - 0.5) < 1e-6 for k in out["keys"])


def test_switches_to_the_person_who_talks_with_a_hard_cut():
    samples = []
    for i in range(40):
        left_talks = i < 20
        wobble = 0.05 if i % 2 else 0.0
        samples.append([
            face(0.2, mouth=(0.1 + wobble) if left_talks else 0.1),
            face(0.8, mouth=0.1 if left_talks else (0.1 + wobble)),
        ])
    out = ft.plan(samples, 0.3, 1.0)
    keys = out["keys"]
    assert keys[5][0] < 0.3 and keys[35][0] > 0.7
    assert out["stats"]["cuts"] == 1
    cut_at = next(i for i, k in enumerate(keys) if k[2])
    assert 15 <= cut_at <= 25


def test_static_non_face_is_dropped():
    samples = []
    for i in range(30):
        speaker = face(0.45, mouth=0.1 + (0.05 if i % 2 else 0))
        flag = face(0.12, cy=0.07, w=0.08)
        speaker["verified"], flag["verified"] = True, False
        samples.append([speaker, flag] if i % 3 else [speaker])
    out = ft.plan(samples, 0.31875, 1.0)
    assert out["stats"]["people"] == 1 and out["stats"]["cuts"] == 0
    assert all(abs(k[0] - 0.45) < 1e-6 for k in out["keys"])


def test_group_shot_when_everyone_fits():
    samples = [[face(0.45, w=0.08), face(0.6, w=0.08)] for _ in range(12)]
    out = ft.plan(samples, 0.5, 1.0)
    assert all(abs(k[0] - 0.525) < 1e-6 for k in out["keys"])


def test_merge_detections_keeps_best_score_and_drops_tiny():
    merged = ft.merge_detections([face(0.5, score=0.7), face(0.51, score=0.95), face(0.9, w=0.005)])
    assert len(merged) == 1 and merged[0]["score"] == 0.95


def test_cli_reports_bad_input_as_json(capsys):
    code = ft.main(["track", "--src", "x", "--start", "5", "--end", "1", "--width", "10", "--height", "10",
                    "--crop-w", "0.5", "--crop-h", "1"])
    assert code == 1
    line = capsys.readouterr().out.strip().splitlines()[-1]
    assert json.loads(line)["ok"] is False
