use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::config::{AppConfig, Profile};
use crate::device::Button;
use crate::hid::{self, ButtonEvent};
use crate::inject::Injector;
use crate::teleop::Teleop;

const LONG_PRESS: Duration = Duration::from_millis(400);

pub enum Event {
    Hid(ButtonEvent),
    Voice { kind: String, msg: String },
}

#[derive(Clone, Serialize)]
pub struct KeyFlash {
    pub id: String,
    pub label: String,
    pub action: String,
    pub pressed: bool,
    pub sent: bool,
    pub line: Option<String>,
}

pub struct Shared {
    pub cfg: AppConfig,
    pub last_asr: String,
    pub voice: String,
    pub last_button: String,
    pub held: HashSet<String>,
    pub press_at: HashMap<String, Instant>,
    pub log: Vec<String>,
    pub teleop: Teleop,
}

impl Shared {
    pub fn new() -> Self {
        let cfg = AppConfig::load();
        let mut teleop = Teleop::default();
        teleop.apply_config(&cfg.teleop);
        Self {
            cfg,
            last_asr: String::new(),
            voice: "starting".into(),
            last_button: String::new(),
            held: HashSet::new(),
            press_at: HashMap::new(),
            log: Vec::new(),
            teleop,
        }
    }
}

pub fn spawn_hid(tx: Sender<Event>, mic_tx: Option<Sender<bool>>) {
    let (hid_tx, hid_rx) = mpsc::channel();
    hid::spawn(hid_tx);
    std::thread::spawn(move || {
        while let Ok(ev) = hid_rx.recv() {
            if ev.button == Some(Button::Mic) {
                if let Some(ref mic_tx) = mic_tx {
                    let _ = mic_tx.send(ev.pressed);
                }
            }
            let _ = tx.send(Event::Hid(ev));
        }
    });
}

pub fn dispatch(
    shared: &Arc<Mutex<Shared>>,
    injector: Option<&mut Injector>,
    ev: Event,
) -> Option<KeyFlash> {
    match ev {
        Event::Voice { kind, msg } => {
            let mut s = shared.lock().unwrap();
            if kind == "text" {
                s.last_asr = msg.clone();
                s.voice = "ready".into();
                drop(s);
                if native_input_suppressed() {
                    if let Some(inj) = injector {
                        let _ = inj.paste_text(&msg);
                    }
                } else {
                    tracing::warn!(
                        "ASR text was not pasted because RC003 native input is not suppressed"
                    );
                }
            } else {
                s.voice = msg;
            }
            None
        }
        Event::Hid(ButtonEvent {
            button,
            pressed,
            code,
        }) => {
            let Some(button) = button else {
                if !pressed {
                    return None;
                }
                let mut s = shared.lock().unwrap();
                let line = format!("键{code} → 未映射");
                s.log.push(line.clone());
                if s.log.len() > 8 {
                    let extra = s.log.len() - 8;
                    s.log.drain(..extra);
                }
                return Some(KeyFlash {
                    id: String::new(),
                    label: format!("键{code}"),
                    action: "未映射".into(),
                    pressed: true,
                    sent: false,
                    line: Some(line),
                });
            };
            let mut s = shared.lock().unwrap();
            let id = button.id().to_string();
            if pressed {
                if !s.held.insert(id.clone()) {
                    return None;
                }
                s.press_at.insert(id.clone(), Instant::now());
                s.last_button = button.label().to_string();
            } else if !s.held.remove(&id) {
                return None;
            }
            let held_for = s
                .press_at
                .remove(&id)
                .map(|t| t.elapsed())
                .unwrap_or(Duration::ZERO);
            let action = describe(&s.cfg, button);
            let profile = s.cfg.profile.clone();
            let mapped = s.cfg.action_for(button).cloned();
            let teleop_cfg = s.cfg.teleop.clone();
            let has_injector = injector.is_some();
            drop(s);

            let mut sent = false;
            match profile {
                Profile::Teleop => {
                    shared
                        .lock()
                        .unwrap()
                        .teleop
                        .set_button(button, pressed, &teleop_cfg);
                    sent = matches!(
                        button,
                        Button::Up
                            | Button::Down
                            | Button::Left
                            | Button::Right
                            | Button::VolumeUp
                            | Button::VolumeDown
                    );
                }
                Profile::Cursor => {
                    if button != Button::Mic {
                        if let Some(map) = mapped {
                            if let Some(inj) = injector {
                                sent = if map.mode == "hold" {
                                    inj.chord(&map.keys, pressed).is_ok()
                                } else if pressed {
                                    false
                                } else {
                                    inj.tap(&map.keys).is_ok()
                                };
                            }
                        }
                    }
                }
            }

            let line = if pressed {
                None
            } else {
                let kind = if held_for >= LONG_PRESS {
                    "长按"
                } else {
                    "短按"
                };
                let ms = held_for.as_millis();
                let mut text = format!("{kind} {} → {action}（{ms}ms）", button.label());
                if profile == Profile::Cursor && button != Button::Mic && !has_injector {
                    text.push_str("（快捷键未发出）");
                }
                let mut s = shared.lock().unwrap();
                s.log.push(text.clone());
                if s.log.len() > 8 {
                    let extra = s.log.len() - 8;
                    s.log.drain(..extra);
                }
                Some(text)
            };

            Some(KeyFlash {
                id,
                label: button.label().into(),
                action,
                pressed,
                sent,
                line,
            })
        }
    }
}

fn native_input_suppressed() -> bool {
    #[cfg(target_os = "linux")]
    {
        crate::evgrab::ready()
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

fn describe(cfg: &AppConfig, button: Button) -> String {
    if button == Button::Mic {
        return "语音识别".into();
    }
    match cfg.profile {
        Profile::Teleop => match button {
            Button::Up => "Y+",
            Button::Down => "Y−",
            Button::Left => "X−",
            Button::Right => "X+",
            Button::VolumeUp => "Z+",
            Button::VolumeDown => "Z−",
            _ => "无轴动作",
        }
        .into(),
        Profile::Cursor => cfg
            .action_for(button)
            .map(|a| format_keys(&a.keys))
            .unwrap_or_else(|| "未映射".into()),
    }
}

fn format_keys(keys: &[String]) -> String {
    let mut out = String::new();
    for k in keys {
        let lower = k.to_ascii_lowercase();
        out.push_str(match lower.as_str() {
            "meta" | "command" | "cmd" => "⌘",
            "alt" | "option" => "⌥",
            "control" | "ctrl" => "⌃",
            "shift" => "⇧",
            "return" | "enter" => "回车",
            "escape" => "Esc",
            "up" => "↑",
            "down" => "↓",
            "left" => "←",
            "right" => "→",
            _ => &lower,
        });
    }
    out
}

pub fn snapshot(shared: &Arc<Mutex<Shared>>) -> serde_json::Value {
    let s = shared.lock().unwrap();
    let profile = match s.cfg.profile {
        Profile::Cursor => "keys",
        Profile::Teleop => "axis",
    };
    serde_json::json!({
        "connected": hid::hid_listed(),
        "hid_ready": hid::hid_ready(),
        "hid_channel": hid::channel(),
        "hid_error": hid::last_error(),
        "ax": crate::inject::accessibility_ok(),
        "profile": profile,
        "voice": s.voice,
        "last_asr": s.last_asr,
        "last_button": s.last_button,
        "held": s.held.iter().cloned().collect::<Vec<_>>(),
        "log": s.log,
        "bind": s.cfg.teleop.bind,
    })
}
