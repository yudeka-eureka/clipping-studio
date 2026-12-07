"""Pembatasan jeda (cooldown) pembuatan job baru per sesi/IP."""
from __future__ import annotations

import math
import threading
import time
from collections import deque


class JobRateLimiter:
    def __init__(self, limit: int = 1, window_seconds: int = 15) -> None:
        self.limit = max(1, limit)
        self.window_seconds = max(1, window_seconds)
        self._events: dict[str, deque[float]] = {}
        self._lock = threading.Lock()

    def retry_after(self, *keys: str, now: float | None = None) -> int:
        """Return remaining wait seconds if any key is currently blocked, else 0."""
        current = time.monotonic() if now is None else now
        cutoff = current - self.window_seconds
        valid_keys = list(dict.fromkeys(k for k in keys if k)) or ["unknown"]
        with self._lock:
            for key in valid_keys:
                events = self._events.get(key)
                if not events:
                    continue
                while events and events[0] <= cutoff:
                    events.popleft()
                if len(events) >= self.limit:
                    return max(1, math.ceil(events[0] + self.window_seconds - current))
        return 0

    def allow(self, *keys: str, now: float | None = None) -> tuple[bool, int]:
        """Return (allowed, retry_after_seconds) for a new job request."""
        current = time.monotonic() if now is None else now
        cutoff = current - self.window_seconds
        # Record one hit per key so multi-key checks stay atomic.
        valid_keys = list(dict.fromkeys(k for k in keys if k))
        if not valid_keys:
            valid_keys = ["unknown"]

        with self._lock:
            for key in valid_keys:
                events = self._events.setdefault(key, deque())
                while events and events[0] <= cutoff:
                    events.popleft()
                if len(events) >= self.limit:
                    retry_after = max(1, math.ceil(events[0] + self.window_seconds - current))
                    return False, retry_after

            for key in valid_keys:
                self._events[key].append(current)

            if len(self._events) > 5000:
                stale = [k for k, q in self._events.items() if not q or q[-1] <= cutoff]
                for k in stale:
                    del self._events[k]

            return True, 0

    def clear(self) -> None:
        with self._lock:
            self._events.clear()
