from __future__ import annotations

import argparse
import signal
import sys
from pathlib import Path

from .bridge import DEFAULT_PROFILE, VibeBridge
from .diagnose import print_snapshot
from .hid_monitor import HIDMonitor
from .inject import KeyInjector
from .suppress import apply_native_key_mute, clear_native_key_mute
from .voice_helper import start_voice_helper


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Turn a Xiaomi Remote 2 Pro (RC003) into a Cursor vibe-coding paddle."
    )
    parser.add_argument(
        "command", nargs="?", default="run", choices=["run", "dump", "diagnose"]
    )
    parser.add_argument("--profile", type=Path, default=DEFAULT_PROFILE)
    args = parser.parse_args(argv)

    if args.command == "diagnose":
        print_snapshot()
        return 0

    injector = KeyInjector()
    bridge = VibeBridge.from_path(injector, args.profile)
    dump_only = args.command == "dump"
    voice_proc = None

    def on_button(name: str, pressed: bool, page: int, usage: int) -> None:
        edge = "DOWN" if pressed else "UP  "
        if dump_only:
            print(f"{edge}  {name:12}  page=0x{page:02X} usage=0x{usage:04X}", flush=True)
            return
        note = bridge.handle(name, pressed)
        if note:
            print(note, flush=True)

    def on_device(connected: bool, label: str) -> None:
        state = "connected" if connected else "disconnected"
        print(f"device {state}: {label}", flush=True)

    monitor = HIDMonitor(on_button, on_device=on_device, raw=dump_only)

    def shutdown(_signum=None, _frame=None) -> None:
        clear_native_key_mute()
        if voice_proc and voice_proc.poll() is None:
            voice_proc.terminate()
        monitor.stop()

    signal.signal(signal.SIGINT, shutdown)
    signal.signal(signal.SIGTERM, shutdown)

    if not dump_only:
        apply_native_key_mute()
        voice_proc = start_voice_helper(injector)
        print(f"profile: {args.profile}")
        print("hold MIC = remote-mic dictation (text appears after you release). Home = Cursor Chat.")
        print("waiting for Bluetooth RC003…  Ctrl+C to quit")
    else:
        print("dump mode — press remote buttons. USB will not produce HID events.")

    try:
        monitor.start()
    finally:
        clear_native_key_mute()
    return 0


if __name__ == "__main__":
    sys.exit(main())
