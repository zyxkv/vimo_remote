"""Mute native RC003 keycodes with hidutil so they do not leak into apps."""

from __future__ import annotations

import json
import subprocess

from .hid_usages import BUTTON_USAGE_IDS, PRODUCT_ID, VENDOR_ID

KEYBOARD_USAGE_PAGE_BASE = 0x700000000


def _mapping_payload() -> str:
    mapping = [
        {
            "HIDKeyboardModifierMappingSrc": KEYBOARD_USAGE_PAGE_BASE | usage,
            "HIDKeyboardModifierMappingDst": KEYBOARD_USAGE_PAGE_BASE,
        }
        for usage in BUTTON_USAGE_IDS
    ]
    return json.dumps({"UserKeyMapping": mapping})


def matching_json() -> str:
    return json.dumps({"VendorID": VENDOR_ID, "ProductID": PRODUCT_ID})


def apply_native_key_mute() -> None:
    subprocess.run(
        [
            "hidutil",
            "property",
            "--matching",
            matching_json(),
            "--set",
            _mapping_payload(),
        ],
        check=False,
        capture_output=True,
        text=True,
    )


def clear_native_key_mute() -> None:
    subprocess.run(
        [
            "hidutil",
            "property",
            "--matching",
            matching_json(),
            "--set",
            json.dumps({"UserKeyMapping": []}),
        ],
        check=False,
        capture_output=True,
        text=True,
    )
