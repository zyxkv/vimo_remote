"""macOS key injection via Quartz, no third-party packages."""

from __future__ import annotations

import ctypes
import ctypes.util
from dataclasses import dataclass

_app_services = ctypes.cdll.LoadLibrary(
    ctypes.util.find_library("ApplicationServices")
    or "/System/Library/Frameworks/ApplicationServices.framework/ApplicationServices"
)

CGEventRef = ctypes.c_void_p
CGEventSourceRef = ctypes.c_void_p

_app_services.CGEventSourceCreate.restype = CGEventSourceRef
_app_services.CGEventSourceCreate.argtypes = [ctypes.c_uint32]
_app_services.CGEventCreateKeyboardEvent.restype = CGEventRef
_app_services.CGEventCreateKeyboardEvent.argtypes = [
    CGEventSourceRef,
    ctypes.c_uint16,
    ctypes.c_bool,
]
_app_services.CGEventSetFlags.argtypes = [CGEventRef, ctypes.c_uint64]
_app_services.CGEventPost.argtypes = [ctypes.c_uint32, CGEventRef]
_app_services.CFRelease.argtypes = [ctypes.c_void_p]

kCGEventSourceStateHIDSystemState = 1
kCGHIDEventTap = 0
kCGEventFlagMaskShift = 0x00020000
kCGEventFlagMaskControl = 0x00040000
kCGEventFlagMaskAlternate = 0x00080000
kCGEventFlagMaskCommand = 0x00100000

KEYCODES: dict[str, int] = {
    "a": 0x00,
    "s": 0x01,
    "d": 0x02,
    "f": 0x03,
    "h": 0x04,
    "g": 0x05,
    "z": 0x06,
    "x": 0x07,
    "c": 0x08,
    "v": 0x09,
    "b": 0x0B,
    "q": 0x0C,
    "w": 0x0D,
    "e": 0x0E,
    "r": 0x0F,
    "y": 0x10,
    "t": 0x11,
    "1": 0x12,
    "2": 0x13,
    "3": 0x14,
    "4": 0x15,
    "6": 0x16,
    "5": 0x17,
    "equal": 0x18,
    "9": 0x19,
    "7": 0x1A,
    "minus": 0x1B,
    "8": 0x1C,
    "0": 0x1D,
    "]": 0x1E,
    "o": 0x1F,
    "u": 0x20,
    "[": 0x21,
    "i": 0x22,
    "p": 0x23,
    "return": 0x24,
    "l": 0x25,
    "j": 0x26,
    "quote": 0x27,
    "k": 0x28,
    "semicolon": 0x29,
    "backslash": 0x2A,
    "comma": 0x2B,
    "slash": 0x2C,
    "n": 0x2D,
    "m": 0x2E,
    "period": 0x2F,
    "tab": 0x30,
    "space": 0x31,
    "grave": 0x32,
    "delete": 0x33,
    "escape": 0x35,
    "command": 0x37,
    "shift": 0x38,
    "option": 0x3A,
    "control": 0x3B,
    "fn": 0x3F,
    "left": 0x7B,
    "right": 0x7C,
    "down": 0x7D,
    "up": 0x7E,
}

MODIFIER_FLAGS: dict[str, int] = {
    "shift": kCGEventFlagMaskShift,
    "control": kCGEventFlagMaskControl,
    "option": kCGEventFlagMaskAlternate,
    "command": kCGEventFlagMaskCommand,
}


@dataclass
class HeldChord:
    keys: tuple[str, ...]
    flags: int


class KeyInjector:
    def __init__(self) -> None:
        self._source = _app_services.CGEventSourceCreate(
            kCGEventSourceStateHIDSystemState
        )
        self._held: HeldChord | None = None

    def tap(self, keys: list[str]) -> None:
        self.down(keys)
        self.up(keys)

    def paste(self, text: str) -> None:
        import subprocess

        front = subprocess.run(
            [
                "osascript",
                "-e",
                'tell application "System Events" to get name of first process whose frontmost is true',
            ],
            capture_output=True,
            text=True,
            check=False,
        ).stdout.strip()
        if front in {"Terminal", "iTerm2", "Alacritty", "kitty", "Warp"}:
            print(f"skip paste into {front} — click the Cursor input box first", flush=True)
            return
        subprocess.run(["pbcopy"], input=text.encode("utf-8"), check=False)
        self.tap(["command", "v"])

    def down(self, keys: list[str]) -> None:
        names = [k.lower() for k in keys]
        flags = 0
        for name in names:
            flags |= MODIFIER_FLAGS.get(name, 0)
        for name in names:
            self._post(name, True, flags)
        self._held = HeldChord(tuple(names), flags)

    def up(self, keys: list[str] | None = None) -> None:
        names = [k.lower() for k in (keys or [])]
        held = self._held
        if not names and held:
            names = list(held.keys)
            flags = held.flags
        else:
            flags = 0
            for name in names:
                flags |= MODIFIER_FLAGS.get(name, 0)
        for name in reversed(names):
            self._post(name, False, flags)
        if held and tuple(names) == held.keys:
            self._held = None

    def _post(self, name: str, down: bool, flags: int) -> None:
        code = KEYCODES.get(name)
        if code is None:
            raise KeyError(f"unknown key {name!r}")
        event = _app_services.CGEventCreateKeyboardEvent(self._source, code, down)
        if not event:
            raise RuntimeError("CGEventCreateKeyboardEvent failed")
        _app_services.CGEventSetFlags(event, flags if down else 0)
        _app_services.CGEventPost(kCGHIDEventTap, event)
        _app_services.CFRelease(event)
