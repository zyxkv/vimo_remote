#[cfg(not(target_os = "macos"))]
mod asr;
#[cfg(not(target_os = "macos"))]
mod atvv;
#[cfg(not(target_os = "macos"))]
mod ble;
mod config;
mod device;
#[cfg(target_os = "linux")]
mod evgrab;
mod hid;
#[cfg(target_os = "macos")]
mod hid_macos;
mod inject;
mod state;
mod teleop;
#[cfg(target_os = "macos")]
mod voice;

use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use tauri::{Emitter, Manager, State};

use crate::config::Profile;
use crate::inject::Injector;
use crate::state::{Event, Shared};

pub struct AppCtx {
    pub shared: Arc<Mutex<Shared>>,
}

fn start_backend() -> (AppCtx, mpsc::Receiver<Event>) {
    let shared = Arc::new(Mutex::new(Shared::new()));
    let (tx, rx) = mpsc::channel::<Event>();

    #[cfg(target_os = "linux")]
    crate::evgrab::spawn();

    #[cfg(target_os = "macos")]
    state::spawn_hid(tx.clone(), None);

    #[cfg(not(target_os = "macos"))]
    let (mic_tx, mic_rx) = mpsc::channel::<bool>();
    #[cfg(not(target_os = "macos"))]
    state::spawn_hid(tx.clone(), Some(mic_tx));

    #[cfg(target_os = "macos")]
    crate::voice::spawn(tx);

    #[cfg(not(target_os = "macos"))]
    {
        let voice_tx = tx;
        std::thread::spawn(move || {
            // Keep at most one utterance queued while Whisper is busy.
            let (pcm_tx, pcm_rx) = std::sync::mpsc::sync_channel::<(Vec<i16>, u32)>(1);
            let asr_tx = voice_tx.clone();
            std::thread::Builder::new()
                .name("rc003-asr".into())
                .spawn(move || {
                    while let Ok((samples, rate)) = pcm_rx.recv() {
                        let _ = asr_tx.send(Event::Voice {
                            kind: "status".into(),
                            msg: "transcribing".into(),
                        });
                        let cfg = crate::config::AppConfig::load();
                        if cfg.asr_command.trim().is_empty() {
                            let _ = asr_tx.send(Event::Voice {
                                kind: "status".into(),
                                msg: "asr-unconfigured".into(),
                            });
                            continue;
                        }
                        match crate::asr::transcribe(&samples, rate, &cfg.asr_command) {
                            Ok(text) => {
                                tracing::info!(chars = text.chars().count(), "ASR completed");
                                let _ = asr_tx.send(Event::Voice {
                                    kind: "text".into(),
                                    msg: text,
                                });
                            }
                            Err(err) => {
                                tracing::warn!("ASR: {err:#}");
                                let status = if err.to_string().contains("too short") {
                                    "too-short"
                                } else if err.to_string().contains("no text")
                                    || err.to_string().contains("silent")
                                {
                                    "empty"
                                } else {
                                    "speech-error"
                                };
                                let _ = asr_tx.send(Event::Voice {
                                    kind: "status".into(),
                                    msg: status.into(),
                                });
                            }
                        }
                    }
                })
                .expect("ASR worker");

            let rt = tokio::runtime::Runtime::new().expect("tokio");
            rt.block_on(async move {
                let log = Arc::new(Mutex::new(Vec::new()));
                crate::ble::run_atvv(log, pcm_tx, voice_tx, mic_rx).await;
            });
        });
    }

    (AppCtx { shared }, rx)
}

fn event_loop(shared: Arc<Mutex<Shared>>, rx: mpsc::Receiver<Event>, app: tauri::AppHandle) {
    let mut injector = Injector::new().ok();
    let mut last_send = Instant::now();
    loop {
        while let Ok(ev) = rx.try_recv() {
            if let Some(flash) = state::dispatch(&shared, injector.as_mut(), ev) {
                let _ = app.emit("remote-key", flash);
            }
        }
        {
            let s = shared.lock().unwrap();
            if s.cfg.profile == Profile::Teleop {
                let period = Duration::from_millis((1000 / s.cfg.teleop.rate_hz.max(1)) as u64);
                if last_send.elapsed() >= period {
                    let _ = s.teleop.send(&s.cfg.teleop);
                    last_send = Instant::now();
                }
            }
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[tauri::command]
fn get_state(ctx: State<AppCtx>) -> Value {
    state::snapshot(&ctx.shared)
}

#[tauri::command]
fn set_profile(ctx: State<AppCtx>, profile: String) {
    let mut s = ctx.shared.lock().unwrap();
    s.cfg.profile = if profile == "axis" || profile == "teleop" {
        Profile::Teleop
    } else {
        Profile::Cursor
    };
    let _ = s.cfg.save();
}

#[tauri::command]
fn open_system(which: String) {
    #[cfg(target_os = "macos")]
    {
        let url = match which.as_str() {
            "ax" => "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
            "input" => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent"
            }
            _ => "x-apple.systempreferences:com.apple.BluetoothSettings",
        };
        let _ = std::process::Command::new("open").arg(url).spawn();
        if which == "input" {
            let _ = std::process::Command::new("open")
                .arg("x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_ListenEvent")
                .spawn();
        }
        if which == "ax" {
            let _ = std::process::Command::new("open")
                .arg("x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Accessibility")
                .spawn();
        }
    }
    #[cfg(target_os = "windows")]
    {
        let _ = which;
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "ms-settings:bluetooth"])
            .spawn();
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = which;
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter("xiaomi_vibe=info,xiaomi_vibe_lib=info,warn")
        .with_target(false)
        .init();

    let (ctx, rx) = start_backend();
    let shared = ctx.shared.clone();

    tauri::Builder::default()
        .manage(ctx)
        .invoke_handler(tauri::generate_handler![
            get_state,
            set_profile,
            open_system
        ])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            crate::hid_macos::start_on_main();
            let handle = app.handle().clone();
            std::thread::spawn(move || event_loop(shared, rx, handle));
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.set_position(tauri::LogicalPosition::new(28.0, 88.0));
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("tauri");
}
