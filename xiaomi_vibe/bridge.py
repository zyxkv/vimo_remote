"""Map RC003 button edges onto a vibe-coding profile."""

from __future__ import annotations

import json
import time
from pathlib import Path
from typing import Any

from .inject import KeyInjector

DEFAULT_PROFILE = Path(__file__).with_name("profiles") / "cursor_vibe.json"
TAP_MAX_S = 0.35


class VibeBridge:
    def __init__(self, injector: KeyInjector, profile: dict[str, Any]) -> None:
        self.injector = injector
        self.profile = profile
        self._down_at: dict[str, float] = {}
        self._ptt = False

    @classmethod
    def from_path(cls, injector: KeyInjector, path: Path | None = None) -> VibeBridge:
        profile_path = path or DEFAULT_PROFILE
        data = json.loads(profile_path.read_text(encoding="utf-8"))
        return cls(injector, data)

    def handle(self, button: str, pressed: bool) -> str:
        spec = self.profile.get("buttons", {}).get(button)
        if not spec:
            return ""
        if pressed:
            self._down_at[button] = time.monotonic()
            if spec.get("hold") == "ptt":
                self._start_ptt()
                return f"{button} ptt-start"
            if "down" in spec:
                self.injector.down(list(spec["down"]))
                return f"{button} down {spec['down']}"
            return f"{button} down"
        held_for = time.monotonic() - self._down_at.pop(button, time.monotonic())
        if spec.get("hold") == "ptt":
            self._stop_ptt()
            if held_for <= TAP_MAX_S and "tap" in spec:
                self.injector.tap(list(spec["tap"]))
                return f"{button} tap {spec['tap']}"
            return f"{button} ptt-stop"
        if "down" in spec:
            self.injector.up(list(spec["down"]))
            return f"{button} up {spec['down']}"
        if "tap" in spec:
            self.injector.tap(list(spec["tap"]))
            return f"{button} tap {spec['tap']}"
        return f"{button} up"

    def _start_ptt(self) -> None:
        if self._ptt:
            return
        chord = list(self.profile.get("ptt_chord", ["control", "option"]))
        self.injector.down(chord)
        self._ptt = True

    def _stop_ptt(self) -> None:
        if not self._ptt:
            return
        chord = list(self.profile.get("ptt_chord", ["control", "option"]))
        self.injector.up(chord)
        self._ptt = False
