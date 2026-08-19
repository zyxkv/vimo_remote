//! Android TV Voice (ATVV) over BLE: IMA ADPCM decode.

#[allow(dead_code)]
pub const SERVICE: &str = "AB5E0001-5A21-4F05-BC7D-AF01F617B664";
pub const TX: &str = "AB5E0002-5A21-4F05-BC7D-AF01F617B664";
pub const AUDIO: &str = "AB5E0003-5A21-4F05-BC7D-AF01F617B664";
pub const CONTROL: &str = "AB5E0004-5A21-4F05-BC7D-AF01F617B664";
pub const GET_CAPS: &[u8] = &[0x0A, 0x01, 0x00, 0x00, 0x03, 0x03];

#[derive(Clone, Debug)]
pub struct Caps {
    pub version: u16,
    pub codec: u8,
    pub frame_size: usize,
    pub sample_rate: u32,
}

impl Caps {
    pub fn parse(data: &[u8]) -> Option<Self> {
        if data.len() < 7 || data[0] != 0x0B {
            return None;
        }
        let version = u16::from_be_bytes([data[1], data[2]]);
        let codecs = data[3];
        let codec = if codecs & 0x02 != 0 { 0x02 } else { 0x01 };
        let mut frame = u16::from_be_bytes([data[5], data[6]]) as usize;
        if frame == 0 {
            frame = 120;
        }
        Some(Self {
            version,
            codec,
            frame_size: frame,
            sample_rate: if codec == 0x02 { 16_000 } else { 8_000 },
        })
    }

    pub fn mic_open(&self) -> Vec<u8> {
        if self.version >= 0x0100 {
            vec![0x0C, 0x00]
        } else {
            vec![0x0C, 0x00, self.codec]
        }
    }
}

pub struct Adpcm {
    predictor: i32,
    step_index: i32,
}

impl Default for Adpcm {
    fn default() -> Self {
        Self {
            predictor: 0,
            step_index: 0,
        }
    }
}

impl Adpcm {
    const STEPS: [i32; 89] = [
        7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60,
        66, 73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371,
        408, 449, 494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878,
        2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845,
        8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086,
        29794, 32767,
    ];
    const INDEX: [i32; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];

    pub fn reset(&mut self, predictor: i32, step_index: i32) {
        self.predictor = predictor.clamp(-32768, 32767);
        self.step_index = step_index.clamp(0, 88);
    }

    pub fn decode(&mut self, data: &[u8]) -> Vec<i16> {
        let mut out = Vec::with_capacity(data.len() * 2);
        for byte in data {
            out.push(self.nibble(byte >> 4));
            out.push(self.nibble(byte & 0x0F));
        }
        out
    }

    fn nibble(&mut self, value: u8) -> i16 {
        let value = value as i32;
        let step = Self::STEPS[self.step_index as usize];
        let mut diff = step >> 3;
        if value & 1 != 0 {
            diff += step >> 2;
        }
        if value & 2 != 0 {
            diff += step >> 1;
        }
        if value & 4 != 0 {
            diff += step;
        }
        if value & 8 != 0 {
            self.predictor -= diff;
        } else {
            self.predictor += diff;
        }
        self.predictor = self.predictor.clamp(-32768, 32767);
        self.step_index = (self.step_index + Self::INDEX[(value & 7) as usize]).clamp(0, 88);
        self.predictor as i16
    }
}

pub fn write_wav(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let payload = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + payload as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + payload).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&payload.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_16k() {
        let c = Caps::parse(&[0x0B, 0x01, 0x00, 0x02, 0x00, 0x00, 0x78]).unwrap();
        assert_eq!(c.sample_rate, 16_000);
        assert_eq!(c.frame_size, 120);
    }
}
