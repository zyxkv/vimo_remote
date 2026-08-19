use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::device::Button;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    Cursor,
    Teleop,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct KeyAction {
    pub keys: Vec<String>,
    #[serde(default = "press_mode_tap")]
    pub mode: String,
}

fn press_mode_tap() -> String {
    "tap".into()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TeleopConfig {
    pub bind: String,
    pub rate_hz: u32,
    pub step: f32,
    pub invert_x: bool,
    pub invert_y: bool,
    pub invert_z: bool,
    /// `json` velocity packet, or `gcode` relative jog strings.
    pub protocol: String,
    pub feed: f32,
}

impl Default for TeleopConfig {
    fn default() -> Self {
        Self {
            bind: "127.0.0.1:9870".into(),
            rate_hz: 30,
            step: 1.0,
            invert_x: false,
            invert_y: false,
            invert_z: false,
            protocol: "json".into(),
            feed: 600.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppConfig {
    pub profile: Profile,
    pub cursor_map: HashMap<String, KeyAction>,
    pub teleop: TeleopConfig,
    pub asr_command: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        let mut cursor_map = HashMap::new();
        let tap = |keys: &[&str]| KeyAction {
            keys: keys.iter().map(|s| s.to_string()).collect(),
            mode: "tap".into(),
        };
        let hold = |keys: &[&str]| KeyAction {
            keys: keys.iter().map(|s| s.to_string()).collect(),
            mode: "hold".into(),
        };
        cursor_map.insert("ok".into(), hold(&["return"]));
        cursor_map.insert("back".into(), tap(&["escape"]));
        cursor_map.insert("power".into(), tap(&["escape"]));
        cursor_map.insert("home".into(), tap(&["meta", "l"]));
        cursor_map.insert("menu".into(), tap(&["meta", "i"]));
        cursor_map.insert("tv".into(), tap(&["meta", "n"]));
        cursor_map.insert("up".into(), hold(&["up"]));
        cursor_map.insert("down".into(), hold(&["down"]));
        cursor_map.insert("left".into(), tap(&["meta", "["]));
        cursor_map.insert("right".into(), tap(&["meta", "]"]));
        cursor_map.insert("volume_up".into(), hold(&["volume_up"]));
        cursor_map.insert("volume_down".into(), hold(&["volume_down"]));
        cursor_map.insert("volume_mute".into(), tap(&["volume_mute"]));
        Self {
            profile: Profile::Cursor,
            cursor_map,
            teleop: TeleopConfig::default(),
            asr_command: String::new(),
        }
    }
}

impl AppConfig {
    pub fn path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("xiaomi-vibe")
            .join("config.json")
    }

    pub fn load() -> Self {
        let path = Self::path();
        std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self)?)?;
        Ok(())
    }

    pub fn action_for(&self, button: Button) -> Option<&KeyAction> {
        self.cursor_map.get(button_key(button))
    }
}

fn button_key(button: Button) -> &'static str {
    match button {
        Button::Mic => "mic",
        Button::Back => "back",
        Button::Ok => "ok",
        Button::Tv => "tv",
        Button::Home => "home",
        Button::Right => "right",
        Button::Left => "left",
        Button::Down => "down",
        Button::Up => "up",
        Button::Menu => "menu",
        Button::Power => "power",
        Button::VolumeMute => "volume_mute",
        Button::VolumeUp => "volume_up",
        Button::VolumeDown => "volume_down",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_cursor_config_maps_every_non_voice_button() {
        let cfg = AppConfig::default();
        for &button in Button::all() {
            if button != Button::Mic {
                assert!(
                    cfg.action_for(button).is_some(),
                    "missing mapping for {button:?}"
                );
            }
        }
    }
}
