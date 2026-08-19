"""IOHIDManager listener for Xiaomi RC003. ctypes only, no PyObjC."""

from __future__ import annotations

import ctypes
import ctypes.util
from collections.abc import Callable

from .hid_usages import PRODUCT_ID, VENDOR_ID, button_for_usage

iokit = ctypes.cdll.LoadLibrary(ctypes.util.find_library("IOKit"))
cf = ctypes.cdll.LoadLibrary(ctypes.util.find_library("CoreFoundation"))

CFIndex = ctypes.c_long
CFStringRef = ctypes.c_void_p
IOHIDManagerRef = ctypes.c_void_p
IOHIDValueRef = ctypes.c_void_p
IOHIDElementRef = ctypes.c_void_p
IOReturn = ctypes.c_int
kCFStringEncodingUTF8 = 0x08000100
kCFNumberSInt32Type = 3
kIOHIDOptionsTypeNone = 0


class CFDictionaryKeyCallBacks(ctypes.Structure):
    _fields_ = [
        ("version", CFIndex),
        ("retain", ctypes.c_void_p),
        ("release", ctypes.c_void_p),
        ("copyDescription", ctypes.c_void_p),
        ("equal", ctypes.c_void_p),
        ("hash", ctypes.c_void_p),
    ]


class CFDictionaryValueCallBacks(ctypes.Structure):
    _fields_ = [
        ("version", CFIndex),
        ("retain", ctypes.c_void_p),
        ("release", ctypes.c_void_p),
        ("copyDescription", ctypes.c_void_p),
        ("equal", ctypes.c_void_p),
    ]


cf.CFStringCreateWithCString.restype = CFStringRef
cf.CFStringCreateWithCString.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_uint32]
cf.CFNumberCreate.restype = ctypes.c_void_p
cf.CFNumberCreate.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_void_p]
cf.CFDictionaryCreateMutable.restype = ctypes.c_void_p
cf.CFDictionaryCreateMutable.argtypes = [
    ctypes.c_void_p,
    CFIndex,
    ctypes.c_void_p,
    ctypes.c_void_p,
]
cf.CFDictionarySetValue.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p]
cf.CFRunLoopGetCurrent.restype = ctypes.c_void_p
cf.CFRunLoopRun.restype = None
cf.CFRunLoopStop.argtypes = [ctypes.c_void_p]
cf.CFRelease.argtypes = [ctypes.c_void_p]
cf.CFStringGetCString.restype = ctypes.c_bool
cf.CFStringGetCString.argtypes = [CFStringRef, ctypes.c_char_p, CFIndex, ctypes.c_uint32]
cf.CFSetGetCount.restype = CFIndex
cf.CFSetGetCount.argtypes = [ctypes.c_void_p]
cf.CFSetGetValues.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_void_p)]

kCFTypeDictionaryKeyCallBacks = CFDictionaryKeyCallBacks.in_dll(
    cf, "kCFTypeDictionaryKeyCallBacks"
)
kCFTypeDictionaryValueCallBacks = CFDictionaryValueCallBacks.in_dll(
    cf, "kCFTypeDictionaryValueCallBacks"
)
kCFRunLoopDefaultMode = ctypes.c_void_p.in_dll(cf, "kCFRunLoopDefaultMode")

iokit.IOHIDManagerCreate.restype = IOHIDManagerRef
iokit.IOHIDManagerCreate.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
iokit.IOHIDManagerSetDeviceMatching.argtypes = [IOHIDManagerRef, ctypes.c_void_p]
iokit.IOHIDManagerScheduleWithRunLoop.argtypes = [
    IOHIDManagerRef,
    ctypes.c_void_p,
    ctypes.c_void_p,
]
iokit.IOHIDManagerOpen.restype = IOReturn
iokit.IOHIDManagerOpen.argtypes = [IOHIDManagerRef, ctypes.c_uint32]
iokit.IOHIDManagerClose.argtypes = [IOHIDManagerRef, ctypes.c_uint32]
iokit.IOHIDManagerCopyDevices.restype = ctypes.c_void_p
iokit.IOHIDManagerCopyDevices.argtypes = [IOHIDManagerRef]
iokit.IOHIDValueGetElement.restype = IOHIDElementRef
iokit.IOHIDValueGetElement.argtypes = [IOHIDValueRef]
iokit.IOHIDValueGetIntegerValue.restype = CFIndex
iokit.IOHIDValueGetIntegerValue.argtypes = [IOHIDValueRef]
iokit.IOHIDElementGetUsagePage.restype = ctypes.c_uint32
iokit.IOHIDElementGetUsagePage.argtypes = [IOHIDElementRef]
iokit.IOHIDElementGetUsage.restype = ctypes.c_uint32
iokit.IOHIDElementGetUsage.argtypes = [IOHIDElementRef]
iokit.IOHIDDeviceGetProperty.restype = ctypes.c_void_p
iokit.IOHIDDeviceGetProperty.argtypes = [ctypes.c_void_p, CFStringRef]

InputValueCallback = ctypes.CFUNCTYPE(
    None, ctypes.c_void_p, IOReturn, ctypes.c_void_p, IOHIDValueRef
)
DeviceCallback = ctypes.CFUNCTYPE(
    None, ctypes.c_void_p, IOReturn, ctypes.c_void_p, ctypes.c_void_p
)

iokit.IOHIDManagerRegisterInputValueCallback.argtypes = [
    IOHIDManagerRef,
    InputValueCallback,
    ctypes.c_void_p,
]
iokit.IOHIDManagerRegisterDeviceMatchingCallback.argtypes = [
    IOHIDManagerRef,
    DeviceCallback,
    ctypes.c_void_p,
]
iokit.IOHIDManagerRegisterDeviceRemovalCallback.argtypes = [
    IOHIDManagerRef,
    DeviceCallback,
    ctypes.c_void_p,
]


def _cf_str(text: str) -> CFStringRef:
    return cf.CFStringCreateWithCString(None, text.encode("utf-8"), kCFStringEncodingUTF8)


def _cf_i32(value: int) -> ctypes.c_void_p:
    number = ctypes.c_int32(value)
    return cf.CFNumberCreate(None, kCFNumberSInt32Type, ctypes.byref(number))


def cf_string_to_str(ref: CFStringRef | None) -> str:
    if not ref:
        return ""
    buf = ctypes.create_string_buffer(1024)
    if cf.CFStringGetCString(ref, buf, 1024, kCFStringEncodingUTF8):
        return buf.value.decode("utf-8", errors="replace")
    return ""


def _matching_dict() -> ctypes.c_void_p:
    mapping = cf.CFDictionaryCreateMutable(
        None,
        0,
        ctypes.byref(kCFTypeDictionaryKeyCallBacks),
        ctypes.byref(kCFTypeDictionaryValueCallBacks),
    )
    cf.CFDictionarySetValue(mapping, _cf_str("VendorID"), _cf_i32(VENDOR_ID))
    cf.CFDictionarySetValue(mapping, _cf_str("ProductID"), _cf_i32(PRODUCT_ID))
    return mapping


class HIDMonitor:
    def __init__(
        self,
        on_button: Callable[[str, bool, int, int], None],
        on_device: Callable[[bool, str], None] | None = None,
        raw: bool = False,
    ) -> None:
        self.on_button = on_button
        self.on_device = on_device
        self.raw = raw
        self._manager: IOHIDManagerRef | None = None
        self._loop = None
        self._keep: list[object] = []

    def start(self) -> None:
        manager = iokit.IOHIDManagerCreate(None, kIOHIDOptionsTypeNone)
        if not manager:
            raise RuntimeError("IOHIDManagerCreate failed")
        self._manager = manager
        matching = _matching_dict()
        iokit.IOHIDManagerSetDeviceMatching(manager, matching)

        value_cb = InputValueCallback(self._on_value)
        match_cb = DeviceCallback(self._on_match)
        remove_cb = DeviceCallback(self._on_remove)
        self._keep.extend([value_cb, match_cb, remove_cb, matching])

        iokit.IOHIDManagerRegisterInputValueCallback(manager, value_cb, None)
        iokit.IOHIDManagerRegisterDeviceMatchingCallback(manager, match_cb, None)
        iokit.IOHIDManagerRegisterDeviceRemovalCallback(manager, remove_cb, None)

        self._loop = cf.CFRunLoopGetCurrent()
        iokit.IOHIDManagerScheduleWithRunLoop(manager, self._loop, kCFRunLoopDefaultMode)
        status = iokit.IOHIDManagerOpen(manager, kIOHIDOptionsTypeNone)
        if status != 0:
            raise RuntimeError(
                f"IOHIDManagerOpen failed ({status:#x}). "
                "Grant Input Monitoring to Terminal/Python in System Settings."
            )
        self._announce_existing()
        cf.CFRunLoopRun()

    def stop(self) -> None:
        if self._loop:
            cf.CFRunLoopStop(self._loop)
        if self._manager:
            iokit.IOHIDManagerClose(self._manager, kIOHIDOptionsTypeNone)
            cf.CFRelease(self._manager)
            self._manager = None

    def _announce_existing(self) -> None:
        devices = iokit.IOHIDManagerCopyDevices(self._manager)
        if not devices:
            if self.on_device:
                self.on_device(False, "waiting for Bluetooth RC003")
            return
        count = int(cf.CFSetGetCount(devices))
        values = (ctypes.c_void_p * max(count, 1))()
        cf.CFSetGetValues(devices, values)
        for i in range(count):
            if self.on_device:
                self.on_device(True, self._device_name(values[i]))
        cf.CFRelease(devices)

    def _device_name(self, device: ctypes.c_void_p) -> str:
        product = cf_string_to_str(iokit.IOHIDDeviceGetProperty(device, _cf_str("Product")))
        transport = cf_string_to_str(
            iokit.IOHIDDeviceGetProperty(device, _cf_str("Transport"))
        )
        return f"{product or 'RC003'} via {transport or 'unknown'}"

    def _on_value(self, _context, _result, _sender, value) -> None:
        element = iokit.IOHIDValueGetElement(value)
        page = int(iokit.IOHIDElementGetUsagePage(element))
        usage = int(iokit.IOHIDElementGetUsage(element))
        pressed = int(iokit.IOHIDValueGetIntegerValue(value)) != 0
        name = button_for_usage(page, usage)
        if name is None and self.raw:
            name = f"page=0x{page:02X} usage=0x{usage:04X}"
        if name is None:
            return
        self.on_button(name, pressed, page, usage)

    def _on_match(self, _context, _result, _sender, device) -> None:
        if self.on_device:
            self.on_device(True, self._device_name(device))

    def _on_remove(self, _context, _result, _sender, device) -> None:
        if self.on_device:
            self.on_device(False, self._device_name(device))
