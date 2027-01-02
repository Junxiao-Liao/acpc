use base64::Engine as _;

pub(crate) struct Osc52Tap {
    sequences: Vec<Vec<u8>>,
    current: Vec<u8>,
    prefix: u8,
    in_sequence: bool,
    escape_pending: bool,
}

impl Osc52Tap {
    pub(crate) fn new() -> Self {
        Self {
            sequences: Vec::new(),
            current: Vec::new(),
            prefix: 0,
            in_sequence: false,
            escape_pending: false,
        }
    }

    pub(crate) fn feed(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            if self.in_sequence {
                self.current.push(byte);
                if self.escape_pending {
                    if byte == b'\\' {
                        let sequence = std::mem::take(&mut self.current);
                        self.sequences.push(sequence);
                        self.in_sequence = false;
                    }
                    self.escape_pending = false;
                } else if byte == 0x07 {
                    let sequence = std::mem::take(&mut self.current);
                    self.sequences.push(sequence);
                    self.in_sequence = false;
                } else if byte == 0x1b {
                    self.escape_pending = true;
                }
                continue;
            }
            self.prefix = match (self.prefix, byte) {
                (0, 0x1b) => 1,
                (1, b']') => 2,
                (2, b'5') => 3,
                (3, b'2') => 4,
                (4, b';') => {
                    self.in_sequence = true;
                    self.current = vec![0x1b, b']', b'5', b'2', b';'];
                    0
                }
                (_, 0x1b) => 1,
                _ => 0,
            };
        }
    }

    pub(crate) fn captured(&self) -> Vec<CapturedClipboard> {
        self.sequences
            .iter()
            .map(|raw| {
                let text = String::from_utf8_lossy(raw).into_owned();
                let payload = text.split(';').nth(2).map_or_default(|part| {
                    part.trim_end_matches(['\x07', '\\', '\x1b']).to_owned()
                });
                CapturedClipboard {
                    raw_sequence: raw.clone(),
                    payload_base64: payload,
                }
            })
            .collect()
    }
}

pub struct CapturedClipboard {
    pub raw_sequence: Vec<u8>,
    pub payload_base64: String,
}

impl CapturedClipboard {
    pub fn decoded(&self) -> Option<String> {
        decode_base64(&self.payload_base64)
    }
}

fn decode_base64(payload: &str) -> Option<String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload)
        .ok()?;
    String::from_utf8(bytes).ok()
}
