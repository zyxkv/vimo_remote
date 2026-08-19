#[cfg(not(target_os = "macos"))]
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use crate::device::{PRODUCT_ID, VENDOR_ID};

#[derive(Clone, Debug)]
pub struct ButtonEvent {
    pub button: Option<crate::device::Button>,
    pub pressed: bool,
    pub code: u16,
}

#[cfg(target_os = "macos")]
mod backend {
    pub use crate::hid_macos::{spawn, HID_READY};
}

#[cfg(not(target_os = "macos"))]
mod backend {
    use super::*;
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Duration;

    use anyhow::Result;
    use hidapi::HidApi;
    use tracing::{info, warn};

    use crate::device::{self, Button};

    pub static HID_READY: AtomicBool = AtomicBool::new(false);

    pub fn spawn(tx: Sender<ButtonEvent>) {
        thread::Builder::new()
            .name("rc003-hid".into())
            .spawn(move || loop {
                if let Err(err) = run_loop(&tx) {
                    warn!("HID loop: {err}");
                    HID_READY.store(false, Ordering::SeqCst);
                }
                thread::sleep(Duration::from_secs(2));
            })
            .expect("hid thread");
    }

    fn run_loop(tx: &Sender<ButtonEvent>) -> Result<()> {
        HID_READY.store(false, Ordering::SeqCst);
        let api = HidApi::new()?;
        let info = api
            .device_list()
            .find(|d| d.vendor_id() == VENDOR_ID && d.product_id() == PRODUCT_ID)
            .ok_or_else(|| anyhow::anyhow!("RC003 HID not found"))?;
        let dev = info.open_device(&api)?;
        HID_READY.store(true, Ordering::SeqCst);
        info!("RC003 HID opened");
        let mut buf = [0u8; 64];
        let mut prev: HashSet<Button> = HashSet::new();
        loop {
            match dev.read_timeout(&mut buf, 500) {
                Ok(0) => continue,
                Ok(n) => {
                    let now: HashSet<Button> = device::parse_usage_report(&buf[..n])
                        .into_iter()
                        .filter_map(Button::from_usage)
                        .collect();
                    for b in now.difference(&prev) {
                        let _ = tx.send(ButtonEvent {
                            button: Some(*b),
                            pressed: true,
                            code: 0,
                        });
                    }
                    for b in prev.difference(&now) {
                        let _ = tx.send(ButtonEvent {
                            button: Some(*b),
                            pressed: false,
                            code: 0,
                        });
                    }
                    prev = now;
                }
                Err(err) => {
                    HID_READY.store(false, Ordering::SeqCst);
                    anyhow::bail!("{err}");
                }
            }
        }
    }
}

pub use backend::spawn;

fn hidapi_listed() -> bool {
    struct Cache {
        at: Instant,
        val: bool,
    }
    static CACHE: std::sync::Mutex<Option<Cache>> = std::sync::Mutex::new(None);
    if let Ok(guard) = CACHE.lock() {
        if let Some(c) = guard.as_ref() {
            if c.at.elapsed() < Duration::from_secs(2) {
                return c.val;
            }
        }
    }
    let val = hidapi::HidApi::new()
        .ok()
        .map(|api| {
            api.device_list()
                .any(|d| d.vendor_id() == VENDOR_ID && d.product_id() == PRODUCT_ID)
        })
        .unwrap_or(false);
    if let Ok(mut guard) = CACHE.lock() {
        *guard = Some(Cache {
            at: Instant::now(),
            val,
        });
    }
    val
}

pub fn hid_listed() -> bool {
    #[cfg(target_os = "macos")]
    if crate::hid_macos::device_present() {
        return true;
    }
    hidapi_listed()
}

pub fn hid_ready() -> bool {
    backend::HID_READY.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn channel() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        crate::hid_macos::channel()
    }
    #[cfg(not(target_os = "macos"))]
    {
        if hid_ready() {
            "listen"
        } else {
            "idle"
        }
    }
}

pub fn last_error() -> String {
    #[cfg(target_os = "macos")]
    {
        crate::hid_macos::last_error()
    }
    #[cfg(not(target_os = "macos"))]
    String::new()
}
