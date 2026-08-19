"""Xiaomi Bluetooth Remote 2 Pro / RC003 HID identity.

USB-C is charge-only. Buttons arrive over Bluetooth HID
(VID 0x2717 / PID 0x32B8). The mic key is keyboard F5 (0x3E) on macOS;
the actual microphone stream is ATVV GATT, not USB audio.

Usages match nijez/open-voice-bridge and HD838A/remote-mic-app.
"""

from __future__ import annotations

VENDOR_ID = 0x2717
PRODUCT_ID = 0x32B8
KEYBOARD_PAGE = 0x07

BUTTON_USAGE_IDS: dict[int, str] = {
    0x003E: "mic",
    0x00F1: "back",
    0x0028: "ok",
    0x0035: "tv",
    0x004A: "home",
    0x004F: "right",
    0x0050: "left",
    0x0051: "down",
    0x0052: "up",
    0x0065: "menu",
    0x0066: "power",
    0x007F: "volume_mute",
    0x0080: "volume_up",
    0x0081: "volume_down",
}

BLUETOOTH_NAMES = frozenset(
    {
        "mi rc",
        "xiaomi bluetooth remote 2 pro",
        "小米蓝牙语音遥控器",
    }
)


def button_for_usage(page: int, usage: int) -> str | None:
    del page  # RC003 reports these usages on the keyboard page; dump mode still prints page.
    return BUTTON_USAGE_IDS.get(usage)
