from __future__ import annotations

import subprocess

from .hid_usages import PRODUCT_ID, VENDOR_ID


def _run(cmd: list[str]) -> str:
    result = subprocess.run(cmd, capture_output=True, text=True, check=False)
    return (result.stdout or "") + (result.stderr or "")


def snapshot() -> str:
    lines = [
        f"Looking for Xiaomi RC003  VID=0x{VENDOR_ID:04X}  PID=0x{PRODUCT_ID:04X}",
        "USB-C on this remote is charge-only. Buttons need Bluetooth HID.",
        "",
        "=== hidutil (Bluetooth HID shows up here after pairing) ===",
    ]
    hid = _run(["hidutil", "list"])
    interesting = [
        line
        for line in hid.splitlines()
        if any(
            token in line.lower()
            for token in ("2717", "32b8", "xiaomi", "mi rc", "remote", "10007", "12984")
        )
    ]
    lines.extend(interesting or ["(no RC003 HID device yet)"])
    lines += ["", "=== Bluetooth ==="]
    bt = _run(["system_profiler", "SPBluetoothDataType"])
    hit = False
    for line in bt.splitlines():
        low = line.lower()
        if any(token in low for token in ("xiaomi", "mi rc", "rc003", "蓝牙语音", "mi bluetooth")):
            lines.append(line)
            hit = True
    if not hit:
        lines.append("(remote not in Bluetooth device list — pair it in System Settings)")
        for line in bt.splitlines()[:40]:
            lines.append(line)
    lines += ["", "=== USB (RC003 will not enumerate as HID) ==="]
    usb = _run(["system_profiler", "SPUSBDataType", "-detailLevel", "mini"])
    for line in usb.splitlines():
        if any(token in line for token in ("Xiaomi", "MI RC", "2717", "32B8")):
            lines.append(line)
            hit = True
    if "Xiaomi" not in "\n".join(lines[-20:]):
        lines.append("(no Xiaomi USB device — expected, the cable only charges)")
    return "\n".join(lines)


def print_snapshot() -> None:
    print(snapshot())
    print()
    print("Pair: System Settings → Bluetooth → hold remote Home ~3s until LED blinks.")
    print("Then grant Input Monitoring + Accessibility to Terminal (or iTerm).")
