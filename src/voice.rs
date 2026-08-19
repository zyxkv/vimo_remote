use std::ffi::CStr;
use std::os::raw::c_char;
use std::sync::mpsc::Sender;
use std::sync::{Mutex, OnceLock};

use crate::state::Event;

static TX: OnceLock<Mutex<Option<Sender<Event>>>> = OnceLock::new();

type VoiceCb = extern "C" fn(*const c_char, *const c_char);

#[cfg(vibe_voice)]
extern "C" {
    fn vibe_voice_start(cb: VoiceCb);
}

extern "C" fn on_voice(kind: *const c_char, msg: *const c_char) {
    let kind = unsafe { CStr::from_ptr(kind) }.to_string_lossy().into_owned();
    let msg = unsafe { CStr::from_ptr(msg) }.to_string_lossy().into_owned();
    if let Some(tx) = TX.get().and_then(|m| m.lock().ok()).and_then(|g| g.clone()) {
        let _ = tx.send(Event::Voice { kind, msg });
    }
}

pub fn spawn(tx: Sender<Event>) {
    let _ = TX.set(Mutex::new(Some(tx)));
    #[cfg(vibe_voice)]
    std::thread::Builder::new()
        .name("rc003-voice".into())
        .spawn(|| unsafe { vibe_voice_start(on_voice) })
        .expect("voice thread");
    #[cfg(not(vibe_voice))]
    {
        if let Some(tx) = TX.get().and_then(|m| m.lock().ok()).and_then(|g| g.clone()) {
            let _ = tx.send(Event::Voice {
                kind: "status".into(),
                msg: "unavailable".into(),
            });
        }
    }
}
