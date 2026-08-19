//! Xiaomi Bluetooth Remote 2 Pro / RC003 identity.

pub const VENDOR_ID: u16 = 0x2717;
pub const PRODUCT_ID: u16 = 0x32B8;
#[allow(dead_code)]
pub const KEYBOARD_PAGE: u16 = 0x07;

#[allow(dead_code)]
pub const BLE_NAMES: &[&str] = &[
    "小米蓝牙语音遥控器",
    "MI RC",
    "Xiaomi Bluetooth Remote 2 Pro",
    "Xiaomi Bluetooth Remote",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    Mic,
    Back,
    Ok,
    Tv,
    Home,
    Right,
    Left,
    Down,
    Up,
    Menu,
    Power,
    VolumeMute,
    VolumeUp,
    VolumeDown,
}

impl Button {
    pub fn from_usage(usage: u16) -> Option<Self> {
        Some(match usage {
            0x003E => Self::Mic,
            0x00F1 => Self::Back,
            0x0028 => Self::Ok,
            0x0035 => Self::Tv,
            0x004A => Self::Home,
            0x004F => Self::Right,
            0x0050 => Self::Left,
            0x0051 => Self::Down,
            0x0052 => Self::Up,
            0x0065 => Self::Menu,
            0x0066 => Self::Power,
            0x007F => Self::VolumeMute,
            0x0080 => Self::VolumeUp,
            0x0081 => Self::VolumeDown,
            _ => return None,
        })
    }

    #[allow(dead_code)]
    pub fn from_hid(page: u16, usage: u16) -> Option<Self> {
        if page == 0x0C {
            return match usage {
                0x00E9 => Some(Self::VolumeUp),
                0x00EA => Some(Self::VolumeDown),
                0x00E2 => Some(Self::VolumeMute),
                0x0030 => Some(Self::Power),
                0x0040 => Some(Self::Menu),
                0x0223 => Some(Self::Home),
                0x0224 => Some(Self::Back),
                _ => None,
            };
        }
        Self::from_usage(usage)
    }

    #[allow(dead_code)]
    pub fn from_mac_keycode(code: u16) -> Option<Self> {
        Some(match code {
            0x7E => Self::Up,
            0x7D => Self::Down,
            0x7B => Self::Left,
            0x7C => Self::Right,
            0x24 | 0x4C => Self::Ok,
            0x35 => Self::Back,
            0x60 => Self::Mic,
            0x73 => Self::Home,
            0x6E => Self::Menu,
            0x10 => Self::Tv,
            0x48 => Self::VolumeUp,
            0x49 => Self::VolumeDown,
            0x4A => Self::VolumeMute,
            0x7F => Self::Power,
            _ => return None,
        })
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Mic => "mic",
            Self::Back => "back",
            Self::Ok => "ok",
            Self::Tv => "tv",
            Self::Home => "home",
            Self::Right => "right",
            Self::Left => "left",
            Self::Down => "down",
            Self::Up => "up",
            Self::Menu => "menu",
            Self::Power => "power",
            Self::VolumeMute => "mute",
            Self::VolumeUp => "volup",
            Self::VolumeDown => "voldown",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Mic => "语音",
            Self::Back => "返回",
            Self::Ok => "OK",
            Self::Tv => "TV",
            Self::Home => "主页",
            Self::Right => "右",
            Self::Left => "左",
            Self::Down => "下",
            Self::Up => "上",
            Self::Menu => "菜单",
            Self::Power => "电源",
            Self::VolumeMute => "静音",
            Self::VolumeUp => "音量+",
            Self::VolumeDown => "音量-",
        }
    }

    pub fn all() -> &'static [Button] {
        &[
            Self::Mic,
            Self::Up,
            Self::Down,
            Self::Left,
            Self::Right,
            Self::Ok,
            Self::Back,
            Self::Home,
            Self::Menu,
            Self::Tv,
            Self::VolumeUp,
            Self::VolumeDown,
            Self::VolumeMute,
            Self::Power,
        ]
    }
}

#[allow(dead_code)]
pub fn name_looks_like_rc003(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    BLE_NAMES
        .iter()
        .any(|s| n.contains(&s.to_ascii_lowercase()))
        || n.contains("小米")
        || n.contains("语音遥控")
        || n.contains("rc003")
}

#[allow(dead_code)]
pub fn parse_usage_report(data: &[u8]) -> Vec<u16> {
    if data.is_empty() {
        return Vec::new();
    }
    let mut bytes = data;
    if data.len() % 2 == 1 && data[0] <= 8 {
        bytes = &data[1..];
    }
    if bytes.len() % 2 != 0 {
        return parse_boot_keyboard(data);
    }
    let mut usages = Vec::new();
    for chunk in bytes.chunks_exact(2) {
        let usage = u16::from_le_bytes([chunk[0], chunk[1]]);
        if usage != 0 {
            usages.push(usage);
        }
    }
    if usages.is_empty() {
        parse_boot_keyboard(data)
    } else {
        usages
    }
}

#[allow(dead_code)]
fn parse_boot_keyboard(data: &[u8]) -> Vec<u16> {
    if data.len() < 3 {
        return Vec::new();
    }
    let keys = if data.len() >= 8 && data[0] <= 8 && data[1] == 0 {
        &data[2..]
    } else {
        data
    };
    keys.iter()
        .copied()
        .filter(|k| *k != 0)
        .map(u16::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpad_usages() {
        assert_eq!(Button::from_usage(0x52), Some(Button::Up));
        assert_eq!(Button::from_usage(0x51), Some(Button::Down));
        assert_eq!(Button::from_usage(0x50), Some(Button::Left));
        assert_eq!(Button::from_usage(0x4F), Some(Button::Right));
        assert_eq!(Button::from_usage(0x80), Some(Button::VolumeUp));
        assert_eq!(Button::from_usage(0x81), Some(Button::VolumeDown));
        assert_eq!(Button::from_hid(0x0C, 0xE9), Some(Button::VolumeUp));
        assert_eq!(Button::from_mac_keycode(0x24), Some(Button::Ok));
        assert_eq!(Button::from_mac_keycode(0x7E), Some(Button::Up));
        assert_eq!(Button::from_mac_keycode(0x60), Some(Button::Mic));
    }

    #[test]
    fn usage_pairs() {
        let report = [0x52, 0x00, 0x80, 0x00];
        let u = parse_usage_report(&report);
        assert!(u.contains(&0x52));
        assert!(u.contains(&0x80));
    }
}
