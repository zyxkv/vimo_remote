use std::net::UdpSocket;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use serde::Serialize;

use crate::config::TeleopConfig;
use crate::device::Button;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Twist {
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
}

#[derive(Serialize)]
struct Packet<'a> {
    schema: &'static str,
    device: &'static str,
    vx: f32,
    vy: f32,
    vz: f32,
    protocol: &'a str,
    ts_ms: u128,
}

#[derive(Default)]
pub struct Teleop {
    pub held: Twist,
    socket: Option<UdpSocket>,
    target: String,
}

impl Teleop {
    pub fn apply_config(&mut self, cfg: &TeleopConfig) {
        self.target = cfg.bind.clone();
        if self.socket.is_none() {
            self.socket = UdpSocket::bind("0.0.0.0:0").ok();
            if let Some(s) = &self.socket {
                let _ = s.set_nonblocking(true);
            }
        }
    }

    pub fn set_button(&mut self, button: Button, pressed: bool, cfg: &TeleopConfig) {
        let mag = if pressed { cfg.step } else { 0.0 };
        match button {
            Button::Right => self.held.vx = if cfg.invert_x { -mag } else { mag },
            Button::Left => self.held.vx = if cfg.invert_x { mag } else { -mag },
            Button::Up => self.held.vy = if cfg.invert_y { -mag } else { mag },
            Button::Down => self.held.vy = if cfg.invert_y { mag } else { -mag },
            Button::VolumeUp => self.held.vz = if cfg.invert_z { -mag } else { mag },
            Button::VolumeDown => self.held.vz = if cfg.invert_z { mag } else { -mag },
            _ => {}
        }
        if !pressed {
            match button {
                Button::Right | Button::Left => self.held.vx = 0.0,
                Button::Up | Button::Down => self.held.vy = 0.0,
                Button::VolumeUp | Button::VolumeDown => self.held.vz = 0.0,
                _ => {}
            }
        }
    }

    pub fn is_moving(&self) -> bool {
        self.held.vx != 0.0 || self.held.vy != 0.0 || self.held.vz != 0.0
    }

    pub fn send(&self, cfg: &TeleopConfig) -> Result<()> {
        let Some(socket) = &self.socket else {
            return Ok(());
        };
        if !self.is_moving() {
            return Ok(());
        }
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        if cfg.protocol == "gcode" {
            let dx = self.held.vx;
            let dy = self.held.vy;
            let dz = self.held.vz;
            let line = format!("G91\nG0 X{dx:.3} Y{dy:.3} Z{dz:.3} F{:.0}\n", cfg.feed);
            socket.send_to(line.as_bytes(), &self.target)?;
        } else {
            let pkt = Packet {
                schema: "xiaomi-vibe-teleop/v1",
                device: "rc003",
                vx: self.held.vx,
                vy: self.held.vy,
                vz: self.held.vz,
                protocol: &cfg.protocol,
                ts_ms: ts,
            };
            let bytes = serde_json::to_vec(&pkt)?;
            socket.send_to(&bytes, &self.target)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axes() {
        let cfg = TeleopConfig::default();
        let mut t = Teleop::default();
        t.set_button(Button::Up, true, &cfg);
        t.set_button(Button::VolumeUp, true, &cfg);
        assert_eq!(t.held.vy, 1.0);
        assert_eq!(t.held.vz, 1.0);
        t.set_button(Button::Up, false, &cfg);
        assert_eq!(t.held.vy, 0.0);
        assert_eq!(t.held.vz, 1.0);
    }
}
