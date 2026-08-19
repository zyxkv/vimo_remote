//! Listen to RC003 without requiring IOHIDDeviceOpen.
//!
//! macOS owns the remote as a keyboard. Opening the user-space HID node
//! (`IOHIDDeviceOpen`, especially seize) is often `kIOReturnNotPermitted`
//! (`0xe00002c1`) even after Input Monitoring is granted. The working
//! path is the same as `xiaomi_vibe/hid_monitor.py`: register manager-level
//! input callbacks after `IOHIDManagerOpen(None)`.
//!
//! If HID values never arrive (TCC / WindowServer ate them), a CGEvent
//! tap still sees the translated keys so the demo pad can light.

use std::collections::HashSet;
use std::ffi::{c_char, c_int, c_uint, c_void, CString};
use std::ptr;
use std::slice;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tracing::{info, warn};

use crate::device::{self, Button, PRODUCT_ID, VENDOR_ID};
use crate::hid::ButtonEvent;

pub static HID_READY: AtomicBool = AtomicBool::new(false);
static HID_PRESENT: AtomicBool = AtomicBool::new(false);
static SEIZED: AtomicBool = AtomicBool::new(false);
static TAP_OK: AtomicBool = AtomicBool::new(false);
static HID_FROM_DEVICE: AtomicBool = AtomicBool::new(false);
static MANAGER: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static CTX: AtomicPtr<Ctx> = AtomicPtr::new(ptr::null_mut());
static SWIFT_KEYS: AtomicBool = AtomicBool::new(false);
static LAST_ERR: Mutex<String> = Mutex::new(String::new());
static LAST_MGR_TRY: Mutex<Option<Instant>> = Mutex::new(None);

type CFTypeRef = *const c_void;
type CFAllocatorRef = CFTypeRef;
type CFDictionaryRef = CFTypeRef;
type CFStringRef = CFTypeRef;
type CFRunLoopRef = CFTypeRef;
type CFRunLoopSourceRef = CFTypeRef;
type CFSetRef = CFTypeRef;
type CFMachPortRef = *mut c_void;
type CGEventRef = *mut c_void;
type IOHIDManagerRef = *mut c_void;
type IOHIDValueRef = *mut c_void;
type IOHIDElementRef = *mut c_void;
type IOHIDDeviceRef = *mut c_void;
type IOReturn = i32;
type CFIndex = isize;

const K_CF_NUMBER_SINT32_TYPE: c_int = 3;
const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_IOHID_OPTIONS_NONE: u32 = 0;
const K_IOHID_OPTIONS_SEIZE: u32 = 1;

const K_CG_HID_EVENT_TAP: u32 = 0;
const K_CG_SESSION_EVENT_TAP: u32 = 1;
const K_CG_HEAD_INSERT_EVENT_TAP: u32 = 0;
const K_CG_EVENT_TAP_DEFAULT: u32 = 0;
const K_CG_EVENT_TAP_LISTEN_ONLY: u32 = 1;
const K_CG_EVENT_KEY_DOWN: u32 = 10;
const K_CG_EVENT_KEY_UP: u32 = 11;
const K_CG_KEYBOARD_EVENT_AUTOREPEAT: u32 = 8;
const K_CG_KEYBOARD_EVENT_KEYCODE: u32 = 9;
const K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
const K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;

struct Ctx {
    tx: Sender<ButtonEvent>,
    prev: Mutex<HashSet<Button>>,
    last: Mutex<Option<(Button, bool, Instant)>>,
    attached: Mutex<HashSet<usize>>,
    tried_open: Mutex<HashSet<usize>>,
    tap: AtomicPtr<c_void>,
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFStringCreateWithCString(
        alloc: CFAllocatorRef,
        c_str: *const c_char,
        enc: u32,
    ) -> CFStringRef;
    fn CFNumberGetValue(number: CFTypeRef, the_type: c_int, value_ptr: *mut c_void) -> bool;
    fn CFRunLoopGetMain() -> CFRunLoopRef;
    fn CFRunLoopAddSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFStringRef);
    fn CFRunLoopAddTimer(rl: CFRunLoopRef, timer: *mut c_void, mode: CFStringRef);
    fn CFRunLoopTimerCreate(
        alloc: CFAllocatorRef,
        fire_date: f64,
        interval: f64,
        flags: usize,
        order: CFIndex,
        callout: extern "C" fn(*mut c_void, *mut c_void),
        context: *mut c_void,
    ) -> *mut c_void;
    fn CFAbsoluteTimeGetCurrent() -> f64;
    fn CFSetGetCount(the_set: CFSetRef) -> CFIndex;
    fn CFSetGetValues(the_set: CFSetRef, values: *mut CFTypeRef);
    fn CFRelease(cf: CFTypeRef);
    fn CFMachPortCreateRunLoopSource(
        alloc: CFAllocatorRef,
        port: CFMachPortRef,
        order: CFIndex,
    ) -> CFRunLoopSourceRef;
    static kCFRunLoopCommonModes: CFStringRef;
}

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOHIDManagerCreate(alloc: CFAllocatorRef, options: u32) -> IOHIDManagerRef;
    fn IOHIDManagerSetDeviceMatching(manager: IOHIDManagerRef, matching: CFDictionaryRef);
    fn IOHIDManagerRegisterDeviceMatchingCallback(
        manager: IOHIDManagerRef,
        callback: extern "C" fn(*mut c_void, IOReturn, *mut c_void, IOHIDDeviceRef),
        context: *mut c_void,
    );
    fn IOHIDManagerRegisterDeviceRemovalCallback(
        manager: IOHIDManagerRef,
        callback: extern "C" fn(*mut c_void, IOReturn, *mut c_void, IOHIDDeviceRef),
        context: *mut c_void,
    );
    fn IOHIDManagerRegisterInputValueCallback(
        manager: IOHIDManagerRef,
        callback: extern "C" fn(*mut c_void, IOReturn, *mut c_void, IOHIDValueRef),
        context: *mut c_void,
    );
    fn IOHIDManagerRegisterInputReportCallback(
        manager: IOHIDManagerRef,
        callback: extern "C" fn(
            *mut c_void,
            IOReturn,
            *mut c_void,
            u32,
            u32,
            *mut u8,
            CFIndex,
        ),
        context: *mut c_void,
    );
    fn IOHIDManagerScheduleWithRunLoop(
        manager: IOHIDManagerRef,
        run_loop: CFRunLoopRef,
        mode: CFStringRef,
    );
    fn IOHIDManagerOpen(manager: IOHIDManagerRef, options: u32) -> IOReturn;
    fn IOHIDManagerClose(manager: IOHIDManagerRef, options: u32) -> IOReturn;
    fn IOHIDManagerCopyDevices(manager: IOHIDManagerRef) -> CFSetRef;
    fn IOHIDDeviceOpen(device: IOHIDDeviceRef, options: u32) -> IOReturn;
    fn IOHIDValueGetElement(value: IOHIDValueRef) -> IOHIDElementRef;
    fn IOHIDValueGetIntegerValue(value: IOHIDValueRef) -> CFIndex;
    fn IOHIDElementGetUsage(element: IOHIDElementRef) -> c_uint;
    fn IOHIDElementGetUsagePage(element: IOHIDElementRef) -> c_uint;
    fn IOHIDElementGetDevice(element: IOHIDElementRef) -> IOHIDDeviceRef;
    fn IOHIDDeviceGetProperty(device: IOHIDDeviceRef, key: CFStringRef) -> CFTypeRef;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: u64,
        callback: extern "C" fn(*mut c_void, u32, CGEventRef, *mut c_void) -> CGEventRef,
        user_info: *mut c_void,
    ) -> CFMachPortRef;
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
}

#[cfg(vibe_voice)]
extern "C" {
    fn vibe_keys_start(cb: extern "C" fn(u16, u16, bool)) -> i32;
}

fn diag(msg: impl AsRef<str>) {
    let msg = msg.as_ref();
    info!("{msg}");
    let dir = dirs::config_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("xiaomi-vibe");
    let _ = std::fs::create_dir_all(&dir);
    let line = format!(
        "{} {msg}\n",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    );
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("hid.log"))
    {
        use std::io::Write;
        let _ = f.write_all(line.as_bytes());
    }
}

pub fn device_present() -> bool {
    HID_PRESENT.load(Ordering::SeqCst)
}

pub fn channel() -> &'static str {
    if SEIZED.load(Ordering::SeqCst) {
        "seized"
    } else if HID_FROM_DEVICE.load(Ordering::SeqCst) {
        "listen"
    } else if TAP_OK.load(Ordering::SeqCst) || SWIFT_KEYS.load(Ordering::SeqCst) {
        "tap"
    } else if HID_READY.load(Ordering::SeqCst) {
        "listen"
    } else {
        "idle"
    }
}

pub fn last_error() -> String {
    LAST_ERR.lock().map(|s| s.clone()).unwrap_or_default()
}

fn set_err(msg: impl Into<String>) {
    if let Ok(mut s) = LAST_ERR.lock() {
        *s = msg.into();
    }
}

fn clear_err() {
    if let Ok(mut s) = LAST_ERR.lock() {
        s.clear();
    }
}

fn cfstr(s: &str) -> CFStringRef {
    let c = CString::new(s).unwrap();
    unsafe { CFStringCreateWithCString(ptr::null(), c.as_ptr(), K_CF_STRING_ENCODING_UTF8) }
}

fn hid_key(name: &'static str) -> CFStringRef {
    use std::sync::OnceLock;
    static VID: OnceLock<usize> = OnceLock::new();
    static PID: OnceLock<usize> = OnceLock::new();
    let slot = if name == "VendorID" { &VID } else { &PID };
    *slot.get_or_init(|| cfstr(name) as usize) as CFStringRef
}

unsafe fn cf_i32(number: CFTypeRef) -> Option<i32> {
    if number.is_null() {
        return None;
    }
    let mut v: i32 = 0;
    if CFNumberGetValue(number, K_CF_NUMBER_SINT32_TYPE, &mut v as *mut i32 as *mut c_void) {
        Some(v)
    } else {
        None
    }
}

unsafe fn device_is_rc003(device: IOHIDDeviceRef) -> bool {
    if device.is_null() {
        return false;
    }
    let vid = cf_i32(IOHIDDeviceGetProperty(device, hid_key("VendorID")));
    let pid = cf_i32(IOHIDDeviceGetProperty(device, hid_key("ProductID")));
    vid == Some(VENDOR_ID as i32) && pid == Some(PRODUCT_ID as i32)
}

fn emit(ctx: &Ctx, button: Button, pressed: bool) {
    if let Ok(mut last) = ctx.last.lock() {
        if let Some((b, p, t)) = *last {
            if b == button && p == pressed && t.elapsed() < Duration::from_millis(80) {
                return;
            }
        }
        *last = Some((button, pressed, Instant::now()));
    }
    let _ = ctx.tx.send(ButtonEvent {
        button: Some(button),
        pressed,
        code: 0,
    });
}

fn emit_raw(ctx: &Ctx, code: u16, pressed: bool) {
    let _ = ctx.tx.send(ButtonEvent {
        button: None,
        pressed,
        code,
    });
}

extern "C" fn on_value(ctx: *mut c_void, _res: IOReturn, sender: *mut c_void, value: IOHIDValueRef) {
    if ctx.is_null() || value.is_null() {
        return;
    }
    unsafe {
        let element = IOHIDValueGetElement(value);
        if element.is_null() {
            return;
        }
        let from_el = IOHIDElementGetDevice(element);
        let device = if from_el.is_null() { sender } else { from_el };
        if !device_is_rc003(device) {
            return;
        }
        HID_PRESENT.store(true, Ordering::SeqCst);
        let page = IOHIDElementGetUsagePage(element) as u16;
        let usage = IOHIDElementGetUsage(element) as u16;
        let Some(button) = Button::from_hid(page, usage) else {
            return;
        };
        HID_FROM_DEVICE.store(true, Ordering::SeqCst);
        let pressed = IOHIDValueGetIntegerValue(value) != 0;
        emit(&*(ctx as *const Ctx), button, pressed);
    }
}

extern "C" fn on_report(
    ctx: *mut c_void,
    _res: IOReturn,
    sender: *mut c_void,
    _ty: u32,
    _id: u32,
    report: *mut u8,
    length: CFIndex,
) {
    if ctx.is_null() || report.is_null() || length <= 0 {
        return;
    }
    unsafe {
        if !device_is_rc003(sender) {
            return;
        }
        HID_PRESENT.store(true, Ordering::SeqCst);
        let data = slice::from_raw_parts(report, length as usize);
        let now: HashSet<Button> = device::parse_usage_report(data)
            .into_iter()
            .filter_map(Button::from_usage)
            .collect();
        if now.is_empty() {
            return;
        }
        HID_FROM_DEVICE.store(true, Ordering::SeqCst);
        let ctx = &*(ctx as *const Ctx);
        let mut prev = match ctx.prev.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        for b in now.difference(&prev) {
            emit(ctx, *b, true);
        }
        for b in prev.difference(&now) {
            emit(ctx, *b, false);
        }
        *prev = now;
    }
}

unsafe fn attach_if_rc003(device: IOHIDDeviceRef, ctx_ptr: *mut c_void) {
    if ctx_ptr.is_null() || !device_is_rc003(device) {
        return;
    }
    let ctx = &*(ctx_ptr as *const Ctx);
    let key = device as usize;
    {
        let mut attached = ctx.attached.lock().unwrap();
        if !attached.insert(key) {
            return;
        }
    }
    HID_PRESENT.store(true, Ordering::SeqCst);

    // Seize is optional. Listening uses manager callbacks and does not need
    // IOHIDDeviceOpen. Never retry Open on failure — TCC logs every attempt.
    if ctx.tried_open.lock().unwrap().insert(key) {
        let seize = IOHIDDeviceOpen(device, K_IOHID_OPTIONS_SEIZE);
        if seize == 0 {
            info!("seized RC003 HID device");
            SEIZED.store(true, Ordering::SeqCst);
        } else {
            warn!("RC003 seize denied ({seize:#x}); listening without exclusive grab");
        }
    }
}

extern "C" fn on_match(ctx: *mut c_void, _res: IOReturn, _sender: *mut c_void, device: IOHIDDeviceRef) {
    unsafe { attach_if_rc003(device, ctx) }
}

extern "C" fn on_remove(ctx: *mut c_void, _res: IOReturn, _sender: *mut c_void, device: IOHIDDeviceRef) {
    if ctx.is_null() {
        return;
    }
    unsafe {
        let c = &*(ctx as *const Ctx);
        c.attached.lock().unwrap().remove(&(device as usize));
        if c.attached.lock().unwrap().is_empty() {
            HID_PRESENT.store(false, Ordering::SeqCst);
            HID_FROM_DEVICE.store(false, Ordering::SeqCst);
            SEIZED.store(false, Ordering::SeqCst);
        }
    }
}

unsafe fn attach_existing(manager: IOHIDManagerRef, ctx: *mut c_void) {
    let devices = IOHIDManagerCopyDevices(manager);
    if devices.is_null() {
        return;
    }
    let count = CFSetGetCount(devices).max(0) as usize;
    if count > 0 {
        let mut values = vec![ptr::null(); count];
        CFSetGetValues(devices, values.as_mut_ptr());
        for d in values {
            attach_if_rc003(d as IOHIDDeviceRef, ctx);
        }
    }
    CFRelease(devices);
}

fn distinctive_remote_key(button: Button) -> bool {
    matches!(
        button,
        Button::Mic | Button::Menu | Button::Home | Button::Power
    )
}

extern "C" fn on_tap(
    _proxy: *mut c_void,
    etype: u32,
    event: CGEventRef,
    ctx: *mut c_void,
) -> CGEventRef {
    if ctx.is_null() {
        return event;
    }
    unsafe {
        let ctx = &*(ctx as *const Ctx);
        if etype == K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT || etype == K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT
        {
            let tap = ctx.tap.load(Ordering::SeqCst);
            if !tap.is_null() {
                CGEventTapEnable(tap, true);
            }
            return event;
        }
        if HID_FROM_DEVICE.load(Ordering::SeqCst) {
            return event;
        }
        if event.is_null() || (etype != K_CG_EVENT_KEY_DOWN && etype != K_CG_EVENT_KEY_UP) {
            return event;
        }
        if CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_AUTOREPEAT) != 0 {
            return event;
        }
        let code = CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_KEYCODE) as u16;
        let pressed = etype == K_CG_EVENT_KEY_DOWN;
        if let Some(button) = Button::from_mac_keycode(code) {
            emit(ctx, button, pressed);
            if distinctive_remote_key(button) {
                return ptr::null_mut();
            }
        } else if pressed {
            emit_raw(ctx, code, true);
        }
        event
    }
}

unsafe fn install_tap(ctx: *mut Ctx, rl: CFRunLoopRef) -> CFMachPortRef {
    let mask = (1u64 << K_CG_EVENT_KEY_DOWN) | (1u64 << K_CG_EVENT_KEY_UP);
    let user = ctx as *mut c_void;
    let try_create = |location: u32, options: u32| {
        CGEventTapCreate(
            location,
            K_CG_HEAD_INSERT_EVENT_TAP,
            options,
            mask,
            on_tap,
            user,
        )
    };
    let mut tap = try_create(K_CG_SESSION_EVENT_TAP, K_CG_EVENT_TAP_DEFAULT);
    if tap.is_null() {
        tap = try_create(K_CG_HID_EVENT_TAP, K_CG_EVENT_TAP_DEFAULT);
    }
    if tap.is_null() {
        tap = try_create(K_CG_SESSION_EVENT_TAP, K_CG_EVENT_TAP_LISTEN_ONLY);
    }
    if tap.is_null() {
        set_err("需要辅助功能：在系统设置里勾选「遥控输入」");
        warn!("CGEventTapCreate failed; grant Accessibility to 遥控输入");
        return ptr::null_mut();
    }
    let src = CFMachPortCreateRunLoopSource(ptr::null(), tap, 0);
    if src.is_null() {
        warn!("CFMachPortCreateRunLoopSource failed");
        CFRelease(tap);
        return ptr::null_mut();
    }
    CFRunLoopAddSource(rl, src, kCFRunLoopCommonModes);
    CFRelease(src);
    CGEventTapEnable(tap, true);
    TAP_OK.store(true, Ordering::SeqCst);
    clear_err();
    info!("keyboard event tap installed on main runloop");
    tap
}

unsafe fn start_manager(ctx: *mut Ctx) {
    if HID_READY.load(Ordering::SeqCst) {
        return;
    }
    if let Ok(mut last) = LAST_MGR_TRY.lock() {
        if let Some(t) = *last {
            if t.elapsed() < Duration::from_secs(2) {
                return;
            }
        }
        *last = Some(Instant::now());
    }

    let old = MANAGER.swap(ptr::null_mut(), Ordering::SeqCst);
    if !old.is_null() {
        let _ = IOHIDManagerClose(old, K_IOHID_OPTIONS_NONE);
        CFRelease(old);
    }

    let manager = IOHIDManagerCreate(ptr::null(), K_IOHID_OPTIONS_NONE);
    if manager.is_null() {
        set_err("IOHIDManagerCreate failed");
        return;
    }
    IOHIDManagerSetDeviceMatching(manager, ptr::null());
    IOHIDManagerRegisterInputValueCallback(manager, on_value, ctx as *mut c_void);
    IOHIDManagerRegisterInputReportCallback(manager, on_report, ctx as *mut c_void);
    IOHIDManagerRegisterDeviceMatchingCallback(manager, on_match, ctx as *mut c_void);
    IOHIDManagerRegisterDeviceRemovalCallback(manager, on_remove, ctx as *mut c_void);
    let rl = CFRunLoopGetMain();
    IOHIDManagerScheduleWithRunLoop(manager, rl, kCFRunLoopCommonModes);
    let st = IOHIDManagerOpen(manager, K_IOHID_OPTIONS_NONE);
    if st != 0 {
        if !(TAP_OK.load(Ordering::SeqCst) || SWIFT_KEYS.load(Ordering::SeqCst)) {
            set_err(format!("IOHIDManagerOpen {st:#x}"));
        }
        warn!("IOHIDManagerOpen {st:#x}");
        let _ = IOHIDManagerClose(manager, K_IOHID_OPTIONS_NONE);
        CFRelease(manager);
        return;
    }
    MANAGER.store(manager, Ordering::SeqCst);
    HID_READY.store(true, Ordering::SeqCst);
    attach_existing(manager, ctx as *mut c_void);
    info!("IOHID manager scheduled on main runloop");
}

extern "C" fn retry_channels(_timer: *mut c_void, _info: *mut c_void) {
    if TAP_OK.load(Ordering::SeqCst) || SWIFT_KEYS.load(Ordering::SeqCst) {
        return;
    }
    #[cfg(vibe_voice)]
    unsafe {
        let flags = vibe_keys_start(on_swift_key);
        if flags & 2 != 0 || flags & 4 != 0 {
            TAP_OK.store(true, Ordering::SeqCst);
            SWIFT_KEYS.store(true, Ordering::SeqCst);
            clear_err();
            return;
        }
        if flags & 8 != 0 {
            HID_READY.store(true, Ordering::SeqCst);
        }
    }
    ensure_channels();
}

unsafe fn install_retry_timer() {
    let timer = CFRunLoopTimerCreate(
        ptr::null(),
        CFAbsoluteTimeGetCurrent() + 1.2,
        1.2,
        0,
        0,
        retry_channels,
        ptr::null_mut(),
    );
    if timer.is_null() {
        warn!("CFRunLoopTimerCreate failed");
        return;
    }
    CFRunLoopAddTimer(CFRunLoopGetMain(), timer, kCFRunLoopCommonModes);
}

pub fn spawn(tx: Sender<ButtonEvent>) {
    let ctx = Box::into_raw(Box::new(Ctx {
        tx,
        prev: Mutex::new(HashSet::new()),
        last: Mutex::new(None),
        attached: Mutex::new(HashSet::new()),
        tried_open: Mutex::new(HashSet::new()),
        tap: AtomicPtr::new(ptr::null_mut()),
    }));
    CTX.store(ctx, Ordering::SeqCst);
}

#[cfg(vibe_voice)]
extern "C" fn on_swift_key(page: u16, code: u16, pressed: bool) {
    let ctx = CTX.load(Ordering::SeqCst);
    if ctx.is_null() {
        return;
    }
    unsafe {
        let ctx = &*ctx;
        if page == 0 {
            if let Some(button) = Button::from_mac_keycode(code) {
                SWIFT_KEYS.store(true, Ordering::SeqCst);
                TAP_OK.store(true, Ordering::SeqCst);
                emit(ctx, button, pressed);
            } else if pressed {
                SWIFT_KEYS.store(true, Ordering::SeqCst);
                emit_raw(ctx, code, true);
            }
        } else if let Some(button) = Button::from_hid(page, code) {
            SWIFT_KEYS.store(true, Ordering::SeqCst);
            HID_FROM_DEVICE.store(true, Ordering::SeqCst);
            HID_PRESENT.store(true, Ordering::SeqCst);
            emit(ctx, button, pressed);
        }
    }
}

pub fn start_on_main() {
    diag(format!(
        "start_on_main ax={}",
        crate::inject::accessibility_ok()
    ));
    crate::inject::prompt_accessibility();
    #[cfg(vibe_voice)]
    unsafe {
        let flags = vibe_keys_start(on_swift_key);
        diag(format!("swift keys flags={flags}"));
        if flags & 2 != 0 || flags & 4 != 0 {
            TAP_OK.store(true, Ordering::SeqCst);
            SWIFT_KEYS.store(true, Ordering::SeqCst);
            clear_err();
        } else if flags & 2 == 0 {
            set_err("辅助功能未真正授予这个程序。请在列表里删掉「遥控输入」再重新勾选。");
        }
        if flags & 8 != 0 {
            HID_READY.store(true, Ordering::SeqCst);
        }
    }
    if !(TAP_OK.load(Ordering::SeqCst) || SWIFT_KEYS.load(Ordering::SeqCst)) {
        ensure_channels();
    }
    unsafe {
        install_retry_timer();
    }
}

pub fn ensure_channels() {
    let ctx = CTX.load(Ordering::SeqCst);
    if ctx.is_null() {
        return;
    }
    unsafe {
        start_manager(ctx);
        if !TAP_OK.load(Ordering::SeqCst) {
            let tap = install_tap(ctx, CFRunLoopGetMain());
            (*ctx).tap.store(tap, Ordering::SeqCst);
        }
    }
}
