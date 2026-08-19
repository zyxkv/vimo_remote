use anyhow::{bail, Result};
use arboard::Clipboard;

pub struct Injector {
    inner: Inner,
}

#[cfg(target_os = "macos")]
struct Inner {
    source: CGEventSourceRef,
}

#[cfg(not(target_os = "macos"))]
struct Inner {
    enigo: enigo::Enigo,
}

#[cfg(target_os = "macos")]
type CGEventSourceRef = *mut std::ffi::c_void;
#[cfg(target_os = "macos")]
type CGEventRef = *mut std::ffi::c_void;

#[cfg(target_os = "macos")]
const K_CG_HID_EVENT_TAP: u32 = 0;
#[cfg(target_os = "macos")]
const K_CG_EVENT_SOURCE_USER_DATA: u32 = 19;
#[cfg(target_os = "macos")]
const VIBE_EVENT_MAGIC: i64 = 0x5649_4245;
#[cfg(target_os = "macos")]
const K_CG_EVENT_SOURCE_HID: u32 = 1;
#[cfg(target_os = "macos")]
const FLAG_SHIFT: u64 = 0x0002_0000;
#[cfg(target_os = "macos")]
const FLAG_CONTROL: u64 = 0x0004_0000;
#[cfg(target_os = "macos")]
const FLAG_OPTION: u64 = 0x0008_0000;
#[cfg(target_os = "macos")]
const FLAG_COMMAND: u64 = 0x0010_0000;

#[cfg(target_os = "macos")]
#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceCreate(state: u32) -> CGEventSourceRef;
    fn CGEventCreateKeyboardEvent(source: CGEventSourceRef, key: u16, key_down: bool)
        -> CGEventRef;
    fn CGEventSetFlags(event: CGEventRef, flags: u64);
    fn CGEventSetIntegerValueField(event: CGEventRef, field: u32, value: i64);
    fn CGEventPost(tap: u32, event: CGEventRef);
}

#[cfg(target_os = "macos")]
#[repr(C)]
struct CFDictionaryKeyCallBacks {
    version: isize,
    retain: *const std::ffi::c_void,
    release: *const std::ffi::c_void,
    copy_description: *const std::ffi::c_void,
    equal: *const std::ffi::c_void,
    hash: *const std::ffi::c_void,
}

#[cfg(target_os = "macos")]
#[repr(C)]
struct CFDictionaryValueCallBacks {
    version: isize,
    retain: *const std::ffi::c_void,
    release: *const std::ffi::c_void,
    copy_description: *const std::ffi::c_void,
    equal: *const std::ffi::c_void,
}

#[cfg(target_os = "macos")]
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(cf: *const std::ffi::c_void);
    fn CFDictionaryCreateMutable(
        allocator: *const std::ffi::c_void,
        capacity: isize,
        key_callbacks: *const CFDictionaryKeyCallBacks,
        value_callbacks: *const CFDictionaryValueCallBacks,
    ) -> *mut std::ffi::c_void;
    fn CFDictionarySetValue(
        the_dict: *mut std::ffi::c_void,
        key: *const std::ffi::c_void,
        value: *const std::ffi::c_void,
    );
    static kCFTypeDictionaryKeyCallBacks: CFDictionaryKeyCallBacks;
    static kCFTypeDictionaryValueCallBacks: CFDictionaryValueCallBacks;
    static kCFBooleanTrue: *const std::ffi::c_void;
}

#[cfg(target_os = "macos")]
#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: *const std::ffi::c_void) -> bool;
    static kAXTrustedCheckOptionPrompt: *const std::ffi::c_void;
}

pub fn accessibility_ok() -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        AXIsProcessTrusted()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

pub fn prompt_accessibility() {
    #[cfg(target_os = "macos")]
    unsafe {
        let dict = CFDictionaryCreateMutable(
            std::ptr::null(),
            1,
            &kCFTypeDictionaryKeyCallBacks,
            &kCFTypeDictionaryValueCallBacks,
        );
        if dict.is_null() {
            let _ = AXIsProcessTrusted();
            return;
        }
        CFDictionarySetValue(dict, kAXTrustedCheckOptionPrompt, kCFBooleanTrue);
        let _ = AXIsProcessTrustedWithOptions(dict);
        CFRelease(dict);
    }
}

impl Injector {
    pub fn new() -> Result<Self> {
        Ok(Self {
            inner: Inner::new()?,
        })
    }

    pub fn chord(&mut self, names: &[String], down: bool) -> Result<()> {
        self.inner.chord(names, down)
    }

    pub fn tap(&mut self, names: &[String]) -> Result<()> {
        self.chord(names, true)?;
        self.chord(names, false)
    }

    pub fn paste_text(&mut self, text: &str) -> Result<()> {
        let mut clip = Clipboard::new()?;
        clip.set_text(text)?;
        let paste = if cfg!(target_os = "macos") {
            vec!["meta".into(), "v".into()]
        } else {
            vec!["control".into(), "v".into()]
        };
        self.tap(&paste)
    }
}

#[cfg(target_os = "macos")]
impl Inner {
    fn new() -> Result<Self> {
        let source = unsafe { CGEventSourceCreate(K_CG_EVENT_SOURCE_HID) };
        if source.is_null() {
            bail!("CGEventSourceCreate failed");
        }
        Ok(Self { source })
    }

    fn chord(&mut self, names: &[String], down: bool) -> Result<()> {
        let keys: Vec<String> = names.iter().map(|n| n.to_ascii_lowercase()).collect();
        let flags = modifier_flags(&keys);
        let iter: Box<dyn Iterator<Item = &String>> = if down {
            Box::new(keys.iter())
        } else {
            Box::new(keys.iter().rev())
        };
        for name in iter {
            let Some(code) = keycode(name) else {
                continue;
            };
            unsafe {
                let event = CGEventCreateKeyboardEvent(self.source, code, down);
                if event.is_null() {
                    bail!("CGEventCreateKeyboardEvent failed");
                }
                CGEventSetFlags(event, if down { flags } else { 0 });
                CGEventSetIntegerValueField(event, K_CG_EVENT_SOURCE_USER_DATA, VIBE_EVENT_MAGIC);
                CGEventPost(K_CG_HID_EVENT_TAP, event);
                CFRelease(event as *const std::ffi::c_void);
            }
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
impl Drop for Inner {
    fn drop(&mut self) {
        if !self.source.is_null() {
            unsafe { CFRelease(self.source as *const std::ffi::c_void) }
        }
    }
}

#[cfg(target_os = "macos")]
fn modifier_flags(keys: &[String]) -> u64 {
    let mut flags = 0u64;
    for k in keys {
        flags |= match k.as_str() {
            "shift" => FLAG_SHIFT,
            "control" | "ctrl" => FLAG_CONTROL,
            "alt" | "option" => FLAG_OPTION,
            "meta" | "command" | "cmd" | "super" => FLAG_COMMAND,
            _ => 0,
        };
    }
    flags
}

#[cfg(target_os = "macos")]
fn keycode(name: &str) -> Option<u16> {
    Some(match name {
        "a" => 0x00,
        "s" => 0x01,
        "d" => 0x02,
        "f" => 0x03,
        "h" => 0x04,
        "g" => 0x05,
        "z" => 0x06,
        "x" => 0x07,
        "c" => 0x08,
        "v" => 0x09,
        "b" => 0x0B,
        "q" => 0x0C,
        "w" => 0x0D,
        "e" => 0x0E,
        "r" => 0x0F,
        "y" => 0x10,
        "t" => 0x11,
        "1" => 0x12,
        "2" => 0x13,
        "3" => 0x14,
        "4" => 0x15,
        "6" => 0x16,
        "5" => 0x17,
        "9" => 0x19,
        "7" => 0x1A,
        "8" => 0x1C,
        "0" => 0x1D,
        "]" => 0x1E,
        "o" => 0x1F,
        "u" => 0x20,
        "[" => 0x21,
        "i" => 0x22,
        "p" => 0x23,
        "return" | "enter" => 0x24,
        "l" => 0x25,
        "j" => 0x26,
        "k" => 0x28,
        "n" => 0x2D,
        "m" => 0x2E,
        "tab" => 0x30,
        "space" => 0x31,
        "backspace" | "delete" => 0x33,
        "escape" => 0x35,
        "meta" | "command" | "cmd" | "super" => 0x37,
        "shift" => 0x38,
        "alt" | "option" => 0x3A,
        "control" | "ctrl" => 0x3B,
        "left" => 0x7B,
        "right" => 0x7C,
        "down" => 0x7D,
        "up" => 0x7E,
        other if other.chars().count() == 1 => return keycode(&other.to_ascii_lowercase()),
        _ => return None,
    })
}

#[cfg(not(target_os = "macos"))]
impl Inner {
    fn new() -> Result<Self> {
        let mut settings = enigo::Settings::default();
        settings.open_prompt_to_get_permissions = false;
        Ok(Self {
            enigo: enigo::Enigo::new(&settings)?,
        })
    }

    fn chord(&mut self, names: &[String], down: bool) -> Result<()> {
        use enigo::{Direction, Key, Keyboard};
        let dir = if down {
            Direction::Press
        } else {
            Direction::Release
        };
        let keys: Vec<Key> = names.iter().filter_map(|n| map_key(n)).collect();
        if down {
            for k in &keys {
                self.enigo.key(*k, dir)?;
            }
        } else {
            for k in keys.iter().rev() {
                self.enigo.key(*k, dir)?;
            }
        }
        Ok(())
    }
}

#[cfg(not(target_os = "macos"))]
fn map_key(name: &str) -> Option<enigo::Key> {
    use enigo::Key;
    Some(match name.to_ascii_lowercase().as_str() {
        "return" | "enter" => Key::Return,
        "escape" => Key::Escape,
        "tab" => Key::Tab,
        "space" => Key::Space,
        "up" => Key::UpArrow,
        "down" => Key::DownArrow,
        "left" => Key::LeftArrow,
        "right" => Key::RightArrow,
        "meta" | "command" | "cmd" | "super" | "win" => Key::Meta,
        "control" | "ctrl" => Key::Control,
        "shift" => Key::Shift,
        "alt" | "option" => Key::Alt,
        "backspace" => Key::Backspace,
        "volume_up" | "volumeup" => Key::VolumeUp,
        "volume_down" | "volumedown" => Key::VolumeDown,
        "volume_mute" | "volumemute" | "mute" => Key::VolumeMute,
        other if other.chars().count() == 1 => Key::Unicode(other.chars().next()?),
        _ => return None,
    })
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use super::*;

    #[test]
    fn maps_linux_multimedia_keys() {
        assert!(matches!(map_key("volume_up"), Some(enigo::Key::VolumeUp)));
        assert!(matches!(
            map_key("volume_down"),
            Some(enigo::Key::VolumeDown)
        ));
        assert!(matches!(
            map_key("volume_mute"),
            Some(enigo::Key::VolumeMute)
        ));
    }
}
