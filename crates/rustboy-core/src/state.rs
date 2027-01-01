//! Save-state container: header, ROM fingerprint, payload and checksum.

use std::fmt;

const MAGIC: &[u8; 4] = b"RBST";
const VERSION: u8 = 2;
const HEADER_LEN: usize = 9;
const CHECKSUM_LEN: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateError {
    /// Not a save state, damaged, or from an incompatible version.
    Invalid,
    /// The state belongs to a different cartridge.
    WrongRom,
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Invalid => "save state is damaged or from another version",
            Self::WrongRom => "save state belongs to a different ROM",
        })
    }
}

impl std::error::Error for StateError {}

/// Visits every field in a fixed order; the implementor reads or writes it.
pub(crate) trait StateIo {
    fn bytes(&mut self, data: &mut [u8]);

    fn u8(&mut self, v: &mut u8) {
        self.bytes(std::slice::from_mut(v));
    }
    fn bool(&mut self, v: &mut bool) {
        let mut b = u8::from(*v);
        self.u8(&mut b);
        *v = b != 0;
    }
    fn u16(&mut self, v: &mut u16) {
        let mut b = v.to_le_bytes();
        self.bytes(&mut b);
        *v = u16::from_le_bytes(b);
    }
    fn u32(&mut self, v: &mut u32) {
        let mut b = v.to_le_bytes();
        self.bytes(&mut b);
        *v = u32::from_le_bytes(b);
    }
    fn u64(&mut self, v: &mut u64) {
        let mut b = v.to_le_bytes();
        self.bytes(&mut b);
        *v = u64::from_le_bytes(b);
    }
    /// Framebuffer contents, which a snapshot may leave out.
    fn picture(&mut self, pixels: &mut [u16]) {
        for pixel in pixels {
            self.u16(pixel);
        }
    }
}

pub(crate) struct Writer(Vec<u8>);

impl Writer {
    pub fn new(fingerprint: u32) -> Self {
        let mut out = Vec::with_capacity(96 * 1024);
        out.extend_from_slice(MAGIC);
        out.push(VERSION);
        out.extend_from_slice(&fingerprint.to_le_bytes());
        Self(out)
    }

    pub fn finish(mut self) -> Vec<u8> {
        let sum = fnv1a(&self.0);
        self.0.extend_from_slice(&sum.to_le_bytes());
        self.0
    }
}

impl StateIo for Writer {
    fn bytes(&mut self, data: &mut [u8]) {
        self.0.extend_from_slice(data);
    }
}

pub(crate) struct Reader<'a> {
    rest: &'a [u8],
    truncated: bool,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8], fingerprint: u32) -> Result<Self, StateError> {
        if data.len() < HEADER_LEN + CHECKSUM_LEN || &data[..4] != MAGIC || data[4] != VERSION {
            return Err(StateError::Invalid);
        }
        let (body, sum) = data.split_at(data.len() - CHECKSUM_LEN);
        if fnv1a(body).to_le_bytes() != sum {
            return Err(StateError::Invalid);
        }
        if body[5..HEADER_LEN] != fingerprint.to_le_bytes() {
            return Err(StateError::WrongRom);
        }
        Ok(Self {
            rest: &body[HEADER_LEN..],
            truncated: false,
        })
    }

    pub fn finish(self) -> Result<(), StateError> {
        if self.truncated || !self.rest.is_empty() {
            return Err(StateError::Invalid);
        }
        Ok(())
    }
}

impl StateIo for Reader<'_> {
    fn bytes(&mut self, data: &mut [u8]) {
        match self.rest.split_at_checked(data.len()) {
            Some((head, tail)) => {
                data.copy_from_slice(head);
                self.rest = tail;
            }
            None => self.truncated = true,
        }
    }
}

pub(crate) fn fnv1a(data: &[u8]) -> u32 {
    data.iter().fold(0x811c_9dc5, |hash, &b| {
        (hash ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}
