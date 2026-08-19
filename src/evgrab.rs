//! Keep RC003's native evdev keys away from the desktop.
//!
//! The app reads the same remote through hidraw and injects its configured mapping. Without an
//! evdev grab, Linux also delivers the original Assistant/Search key to Firefox, which steals
//! focus before the ASR result is pasted.

use std::collections::{HashMap, HashSet};
use std::ffi::{c_int, c_ulong};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use tracing::{info, warn};

use crate::device::{PRODUCT_ID, VENDOR_ID};

// _IOW('E', 0x90, int), from linux/input.h. The value is identical on Linux arm64 and x86_64.
const EVIOCGRAB: c_ulong = 0x4004_4590;
// _IOR('E', 0x02, struct input_id), from linux/input.h.
const EVIOCGID: c_ulong = 0x8008_4502;
const BUS_BLUETOOTH: u16 = 0x0005;
static GRAB_READY: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
struct InputId {
    bustype: u16,
    vendor: u16,
    product: u16,
    version: u16,
}

unsafe extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
}

struct Grab {
    file: File,
    path: PathBuf,
}

impl Grab {
    fn acquire(path: PathBuf) -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .open(&path)
            .with_context(|| format!("open {}", path.display()))?;
        // The sysfs lookup and open are separate operations. Confirm the identity on the opened
        // descriptor so an event-number reuse cannot make us grab an unrelated keyboard.
        let id = input_id(&file).with_context(|| format!("identify {}", path.display()))?;
        if id.bustype != BUS_BLUETOOTH || id.vendor != VENDOR_ID || id.product != PRODUCT_ID {
            bail!(
                "refusing to grab {}: input id {:04x}:{:04x}:{:04x}",
                path.display(),
                id.bustype,
                id.vendor,
                id.product
            );
        }
        let result = unsafe { ioctl(file.as_raw_fd(), EVIOCGRAB, 1 as c_int) };
        if result < 0 {
            return Err(io::Error::last_os_error())
                .with_context(|| format!("EVIOCGRAB {}", path.display()));
        }
        Ok(Self { file, path })
    }

    fn is_current(&self) -> bool {
        let Ok(opened) = self.file.metadata() else {
            return false;
        };
        let Ok(current) = std::fs::metadata(&self.path) else {
            return false;
        };
        opened.dev() == current.dev() && opened.ino() == current.ino()
    }
}

impl Drop for Grab {
    fn drop(&mut self) {
        let _ = unsafe { ioctl(self.file.as_raw_fd(), EVIOCGRAB, 0 as c_int) };
    }
}

pub fn spawn() {
    // Acquire once synchronously before HID/ASR can observe the first key. The background thread
    // then follows disconnects and event-number changes.
    let mut grabs: HashMap<PathBuf, Grab> = HashMap::new();
    let mut warned_missing = false;
    refresh_grabs(&mut grabs, &mut warned_missing);

    thread::Builder::new()
        .name("rc003-evgrab".into())
        .spawn(move || loop {
            thread::sleep(Duration::from_millis(250));
            refresh_grabs(&mut grabs, &mut warned_missing);
        })
        .expect("evdev grab thread");
}

pub fn ready() -> bool {
    GRAB_READY.load(Ordering::Acquire)
}

fn refresh_grabs(grabs: &mut HashMap<PathBuf, Grab>, warned_missing: &mut bool) {
    match rc003_event_nodes() {
        Ok(paths) => {
            let desired: HashSet<PathBuf> = paths.iter().cloned().collect();
            grabs.retain(|path, grab| desired.contains(path) && grab.is_current());
            if paths.is_empty() && !*warned_missing {
                warn!("RC003 evdev node not found; native keys are not suppressed");
                *warned_missing = true;
            }
            for path in &paths {
                if grabs.contains_key(path) {
                    continue;
                }
                match Grab::acquire(path.clone()) {
                    Ok(grab) => {
                        info!(path = %path.display(), "RC003 evdev grabbed");
                        grabs.insert(path.clone(), grab);
                        *warned_missing = false;
                    }
                    Err(err) => warn!("RC003 evdev grab: {err:#}"),
                }
            }
            GRAB_READY.store(
                !paths.is_empty() && paths.iter().all(|path| grabs.contains_key(path)),
                Ordering::Release,
            );
        }
        Err(err) => {
            GRAB_READY.store(false, Ordering::Release);
            warn!("RC003 evdev discovery: {err:#}");
        }
    }
}

fn input_id(file: &File) -> Result<InputId> {
    let mut id = InputId::default();
    let result = unsafe { ioctl(file.as_raw_fd(), EVIOCGID, &mut id as *mut InputId) };
    if result < 0 {
        return Err(io::Error::last_os_error()).context("EVIOCGID");
    }
    Ok(id)
}

fn rc003_event_nodes() -> Result<Vec<PathBuf>> {
    let mut nodes = Vec::new();
    for entry in std::fs::read_dir("/sys/class/input").context("list /sys/class/input")? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with("event") {
            continue;
        }
        let device = entry.path().join("device");
        if read_hex(&device.join("id/vendor")) != Some(VENDOR_ID)
            || read_hex(&device.join("id/product")) != Some(PRODUCT_ID)
        {
            continue;
        }
        let path = Path::new("/dev/input").join(name);
        if path.exists() {
            nodes.push(path);
        }
    }
    nodes.sort();
    Ok(nodes)
}

fn read_hex(path: &Path) -> Option<u16> {
    let text = std::fs::read_to_string(path).ok()?;
    u16::from_str_radix(text.trim(), 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eviocgrab_matches_linux_header() {
        assert_eq!(EVIOCGRAB, 0x4004_4590);
        assert_eq!(EVIOCGID, 0x8008_4502);
        assert_eq!(std::mem::size_of::<InputId>(), 8);
    }
}
