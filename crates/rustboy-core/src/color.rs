//! Game Boy Color palette memory and conversion of its 15-bit colours.

use crate::state::StateIo;

/// Auto-increment bit of BCPS and OCPS.
const INCREMENT: u8 = 0x80;

/// Eight palettes of four colours behind one index/data register pair:
/// BCPS/BCPD for the background or OCPS/OCPD for sprites.
#[derive(Clone)]
pub struct PaletteRam {
    /// Little-endian 0bBBBBB_GGGGG_RRRRR values; bit 15 is stored but unused.
    ram: [u8; 64],
    index: u8,
}

impl PaletteRam {
    pub(crate) fn new() -> Self {
        // The boot ROM leaves the palettes white.
        Self {
            ram: [0xff; 64],
            index: 0,
        }
    }

    /// The 15-bit colour of entry `color` (0-3) in `palette` (0-7).
    pub fn color(&self, palette: u8, color: u8) -> u16 {
        let offset = usize::from((palette & 7) * 8 + (color & 3) * 2);
        u16::from_le_bytes([self.ram[offset], self.ram[offset + 1]]) & 0x7fff
    }

    pub(crate) fn read_index(&self) -> u8 {
        self.index | 0x40
    }

    pub(crate) fn write_index(&mut self, value: u8) {
        self.index = value & (INCREMENT | 0x3f);
    }

    pub(crate) fn read_data(&self) -> u8 {
        self.ram[usize::from(self.index & 0x3f)]
    }

    /// While the PPU draws, the data is lost but the index still advances.
    pub(crate) fn write_data(&mut self, value: u8, locked: bool) {
        if !locked {
            self.ram[usize::from(self.index & 0x3f)] = value;
        }
        if self.index & INCREMENT != 0 {
            self.index = INCREMENT | (self.index + 1) & 0x3f;
        }
    }

    pub(crate) fn sync(&mut self, io: &mut impl StateIo) {
        io.bytes(&mut self.ram);
        io.u8(&mut self.index);
    }
}

/// Converts a 15-bit colour to 8-bit red, green and blue. `corrected` mixes
/// the channels like the Game Boy Color's LCD, which bleeds and mutes them;
/// otherwise they are scaled linearly.
pub fn to_rgb(color: u16, corrected: bool) -> [u8; 3] {
    let channel = |shift: u16| color >> shift & 0x1f;
    let (r, g, b) = (channel(0), channel(5), channel(10));
    if corrected {
        // The weights add up to 32, so the brightest sum is 31 * 32 = 992.
        [
            r * 26 + g * 4 + b * 2,
            g * 24 + b * 8,
            r * 6 + g * 4 + b * 22,
        ]
        .map(|sum| (sum.min(960) >> 2) as u8)
    } else {
        [r, g, b].map(|c| (c << 3 | c >> 2) as u8)
    }
}
