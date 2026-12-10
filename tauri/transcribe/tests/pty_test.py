#!/usr/bin/env python3
"""Interactive stop prompt, on a real pseudo-terminal (Linux/macOS).

    cargo build && python3 tests/pty_test.py [path/to/clipping-transcribe]

Covers what the Rust integration tests cannot: Esc and Ctrl+C read as keys in raw mode, the
"stop and save?" question (also for SIGTERM, as decided for this tool), whisper being paused
while the question is on screen, and "no" resuming it.
"""
import json
import os
import pty
import re
import select
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
BINARY = Path(sys.argv.pop(1) if len(sys.argv) > 1 else HERE.parent / "target" / "debug" / "clipping-transcribe")
SEGMENT = re.compile(rb"\[\d+:\d\d \xe2\x86\x92 \d+:\d\d\] segment (\d+)")


class Session:
    def __init__(self, work: Path, *extra: str, segments: int = 30, delay: str = "0.25"):
        master, slave = pty.openpty()
        env = dict(os.environ, FAKE_LOG=str(work / "calls.log"), FAKE_SEGMENTS=str(segments), FAKE_DELAY=delay)
        self.proc = subprocess.Popen(
            [str(BINARY), str(work / "talk.mp4"), "--whisper", str(work / "whisper"), "--ffmpeg", str(work / "ffmpeg"),
             "-m", str(work / "ggml-test.bin"), "-l", "en", *extra],
            stdin=slave, stdout=slave, stderr=slave, env=env, start_new_session=True,
        )
        os.close(slave)
        self.master = master
        self.buf = b""

    def pump(self, seconds: float) -> None:
        end = time.time() + seconds
        while time.time() < end:
            ready, _, _ = select.select([self.master], [], [], max(0.0, end - time.time()))
            if not ready:
                break
            try:
                chunk = os.read(self.master, 4096)
            except OSError:
                break
            if not chunk:
                break
            self.buf += chunk

    def expect(self, pattern: bytes, timeout: float = 10.0) -> None:
        end = time.time() + timeout
        while pattern not in self.buf:
            if time.time() > end:
                raise AssertionError(f"timed out waiting for {pattern!r}; screen so far:\n{self.buf.decode(errors='replace')}")
            self.pump(0.1)

    def segments(self) -> int:
        return len(SEGMENT.findall(self.buf))

    def wait_segments(self, n: int, timeout: float = 10.0) -> None:
        end = time.time() + timeout
        while self.segments() < n:
            if time.time() > end:
                raise AssertionError(f"only {self.segments()} segments:\n{self.buf.decode(errors='replace')}")
            self.pump(0.1)

    def send(self, data: bytes) -> None:
        os.write(self.master, data)

    def finish(self, timeout: float = 15.0) -> int:
        end = time.time() + timeout
        while self.proc.poll() is None and time.time() < end:
            self.pump(0.1)
        self.pump(0.2)
        os.close(self.master)
        if self.proc.poll() is None:
            self.proc.kill()
            raise AssertionError("did not exit")
        return self.proc.returncode


class StopPrompt(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.work = Path(self.tmp.name)
        for name, src in [("whisper", "fake-whisper.sh"), ("ffmpeg", "fake-ffmpeg.sh")]:
            dst = self.work / name
            dst.write_text((HERE / "fixtures" / src).read_text())
            dst.chmod(0o755)
        (self.work / "ggml-test.bin").write_bytes(b"model")
        (self.work / "talk.mp4").write_bytes(b"video")

    def tearDown(self):
        self.tmp.cleanup()

    def test_esc_pauses_asks_and_no_resumes(self):
        out = self.work / "out.srt"
        s = Session(self.work, "-o", str(out), segments=12)
        s.wait_segments(2)
        s.send(b"\x1b")
        s.expect(b"Paused. Stop and save?")
        self.assertIn(str(out).encode(), s.buf)
        # Paused: no new segments while the question is on screen (one may already be in flight).
        before = s.segments()
        s.pump(1.5)
        self.assertLessEqual(s.segments(), before + 1, "whisper kept running while paused")
        s.send(b"n")
        s.expect(b"no, continuing.")
        self.assertEqual(s.finish(), 0, s.buf.decode(errors="replace"))
        self.assertEqual(out.read_text().count(" --> "), 12)

    def test_ctrl_c_then_yes_saves_the_finished_part(self):
        out = self.work / "out.json"
        s = Session(self.work, "-o", str(out))
        s.wait_segments(3)
        s.send(b"\x03")
        s.expect(b"Stop and save?")
        s.send(b"y")
        s.expect(b"yes, stopping.")
        self.assertEqual(s.finish(), 130)
        saved = json.loads(out.read_text())
        self.assertFalse(saved["complete"])
        self.assertEqual(len(saved["segments"]), s.segments())
        self.assertIn(b"Saved the finished part", s.buf)

    def test_sigterm_with_a_terminal_asks_too(self):
        out = self.work / "out.txt"
        s = Session(self.work, "-o", str(out))
        s.wait_segments(2)
        s.proc.send_signal(signal.SIGTERM)
        s.expect(b"Received SIGTERM. Paused. Stop and save?")
        s.send(b"y")
        self.assertEqual(s.finish(), 143)
        self.assertEqual(len(out.read_text().splitlines()), s.segments())

    def test_second_ctrl_c_while_asking_stops(self):
        out = self.work / "out.vtt"
        s = Session(self.work, "-o", str(out))
        s.wait_segments(2)
        s.send(b"\x03")
        s.expect(b"[y/N]")
        s.send(b"\x03")
        self.assertEqual(s.finish(), 130)
        self.assertTrue(out.read_text().startswith("WEBVTT"))

    def test_enter_means_no(self):
        s = Session(self.work, segments=6)
        s.wait_segments(1)
        s.send(b"\x1b")
        s.expect(b"[y/N]")
        s.send(b"\r")
        s.expect(b"no, continuing.")
        self.assertEqual(s.finish(), 0)
        self.assertEqual(s.segments(), 6)

    def test_hangup_saves_without_asking(self):
        out = self.work / "out.srt"
        s = Session(self.work, "-o", str(out))
        s.wait_segments(2)
        s.proc.send_signal(signal.SIGHUP)
        self.assertEqual(s.finish(), 129)
        self.assertNotIn(b"[y/N]", s.buf)
        self.assertGreaterEqual(out.read_text().count(" --> "), 2)

    def test_terminal_is_restored(self):
        s = Session(self.work, segments=2, delay="0")
        self.assertEqual(s.finish(), 0)
        # No raw-mode leftovers: every line ended in \r\n while raw, and the status line was cleared.
        self.assertIn(b"segment 1\r\n", s.buf)


if __name__ == "__main__":
    if not BINARY.is_file():
        sys.exit(f"build first: {BINARY} not found")
    unittest.main(verbosity=2)
