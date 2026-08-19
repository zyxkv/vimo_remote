"""Launch the ATVV speech helper and paste recognized text."""

from __future__ import annotations

import subprocess
import sys
import threading
from pathlib import Path

from .inject import KeyInjector

ROOT = Path(__file__).resolve().parent.parent
APP = ROOT / "build" / "XiaomiVibeVoice.app" / "Contents" / "MacOS" / "XiaomiVibeVoice"


def start_voice_helper(injector: KeyInjector) -> subprocess.Popen[str] | None:
    if not APP.exists():
        print(f"voice helper missing: {APP}", flush=True)
        return None
    proc = subprocess.Popen(
        [str(APP)],
        stdout=subprocess.PIPE,
        stderr=sys.stderr,
        text=True,
        bufsize=1,
    )

    def reader() -> None:
        assert proc.stdout is not None
        for line in proc.stdout:
            line = line.rstrip("\n")
            if line.startswith("TEXT\t"):
                text = line.split("\t", 1)[1].strip()
                if text:
                    print(f"voice text: {text}", flush=True)
                    injector.paste(text)

    threading.Thread(target=reader, daemon=True).start()
    print("voice helper started — hold MIC to dictate into the focused field", flush=True)
    return proc
