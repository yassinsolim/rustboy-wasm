//! Read-only views for the hardware debugger: disassembly, tiles and sprites.

use crate::GameBoy;
use crate::ppu::Ppu;

pub const ATLAS_WIDTH: usize = 128;
pub const ATLAS_HEIGHT: usize = 192;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instruction {
    pub address: u16,
    pub bytes: [u8; 3],
    pub len: u8,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sprite {
    pub index: u8,
    /// Raw OAM coordinates: the screen origin is (8, 16).
    pub y: u8,
    pub x: u8,
    pub tile: u8,
    pub attributes: u8,
}

const R8: [&str; 8] = ["b", "c", "d", "e", "h", "l", "[hl]", "a"];
const R16: [&str; 4] = ["bc", "de", "hl", "sp"];
const R16_STACK: [&str; 4] = ["bc", "de", "hl", "af"];
const INDIRECT: [&str; 4] = ["[bc]", "[de]", "[hl+]", "[hl-]"];
const CONDITION: [&str; 4] = ["nz", "z", "nc", "c"];
const ALU: [&str; 8] = [
    "add a,", "adc a,", "sub a,", "sbc a,", "and a,", "xor a,", "or a,", "cp a,",
];
const ROTATE: [&str; 8] = ["rlc", "rrc", "rl", "rr", "sla", "sra", "swap", "srl"];

/// Decodes the instruction at `address`. The text is valid input for the
/// assembler in `rustboy-roms`; undefined opcodes become `db` lines.
pub fn disassemble(read: impl Fn(u16) -> u8, address: u16) -> Instruction {
    let bytes = [0, 1, 2].map(|i| read(address.wrapping_add(i)));
    let op = bytes[0];
    let n = bytes[1];
    let nn = u16::from_le_bytes([bytes[1], bytes[2]]);
    let (y, z) = (usize::from(op >> 3 & 7), usize::from(op & 7));
    let pair = y >> 1;
    let relative = || {
        address
            .wrapping_add(2)
            .wrapping_add_signed(i16::from(n as i8))
    };
    let signed = || {
        let value = n as i8;
        let sign = if value < 0 { '-' } else { '+' };
        format!("{sign}${:02x}", value.unsigned_abs())
    };

    let (len, text) = match op {
        0x00 => (1, "nop".into()),
        0x08 => (3, format!("ld [${nn:04x}], sp")),
        0x10 => (2, "stop".into()),
        0x18 => (2, format!("jr ${:04x}", relative())),
        0x20 | 0x28 | 0x30 | 0x38 => (2, format!("jr {}, ${:04x}", CONDITION[y - 4], relative())),
        0x07 => (1, "rlca".into()),
        0x0f => (1, "rrca".into()),
        0x17 => (1, "rla".into()),
        0x1f => (1, "rra".into()),
        0x27 => (1, "daa".into()),
        0x2f => (1, "cpl".into()),
        0x37 => (1, "scf".into()),
        0x3f => (1, "ccf".into()),
        0x01..=0x3f => match (z, y & 1) {
            (1, 0) => (3, format!("ld {}, ${nn:04x}", R16[pair])),
            (1, _) => (1, format!("add hl, {}", R16[pair])),
            (2, 0) => (1, format!("ld {}, a", INDIRECT[pair])),
            (2, _) => (1, format!("ld a, {}", INDIRECT[pair])),
            (3, 0) => (1, format!("inc {}", R16[pair])),
            (3, _) => (1, format!("dec {}", R16[pair])),
            (4, _) => (1, format!("inc {}", R8[y])),
            (5, _) => (1, format!("dec {}", R8[y])),
            _ => (2, format!("ld {}, ${n:02x}", R8[y])),
        },
        0x76 => (1, "halt".into()),
        0x40..=0x7f => (1, format!("ld {}, {}", R8[y], R8[z])),
        0x80..=0xbf => (1, format!("{} {}", ALU[y], R8[z])),
        0xc0 | 0xc8 | 0xd0 | 0xd8 => (1, format!("ret {}", CONDITION[y])),
        0xc2 | 0xca | 0xd2 | 0xda => (3, format!("jp {}, ${nn:04x}", CONDITION[y])),
        0xc4 | 0xcc | 0xd4 | 0xdc => (3, format!("call {}, ${nn:04x}", CONDITION[y])),
        0xc1 | 0xd1 | 0xe1 | 0xf1 => (1, format!("pop {}", R16_STACK[pair])),
        0xc5 | 0xd5 | 0xe5 | 0xf5 => (1, format!("push {}", R16_STACK[pair])),
        0xc3 => (3, format!("jp ${nn:04x}")),
        0xc9 => (1, "ret".into()),
        0xcd => (3, format!("call ${nn:04x}")),
        0xd9 => (1, "reti".into()),
        0xe0 => (2, format!("ldh [$ff{n:02x}], a")),
        0xf0 => (2, format!("ldh a, [$ff{n:02x}]")),
        0xe2 => (1, "ldh [c], a".into()),
        0xf2 => (1, "ldh a, [c]".into()),
        0xea => (3, format!("ld [${nn:04x}], a")),
        0xfa => (3, format!("ld a, [${nn:04x}]")),
        0xe8 => (2, format!("add sp, {}", signed())),
        0xf8 => (2, format!("ld hl, sp{}", signed())),
        0xf9 => (1, "ld sp, hl".into()),
        0xe9 => (1, "jp hl".into()),
        0xf3 => (1, "di".into()),
        0xfb => (1, "ei".into()),
        0xcb => {
            let (operation, register) = (usize::from(n >> 3 & 7), R8[usize::from(n & 7)]);
            let text = match n >> 6 {
                0 => format!("{} {register}", ROTATE[operation]),
                1 => format!("bit {operation}, {register}"),
                2 => format!("res {operation}, {register}"),
                _ => format!("set {operation}, {register}"),
            };
            (2, text)
        }
        0xc7 | 0xcf | 0xd7 | 0xdf | 0xe7 | 0xef | 0xf7 | 0xff => {
            (1, format!("rst ${:02x}", op & 0x38))
        }
        0xc6 | 0xce | 0xd6 | 0xde | 0xe6 | 0xee | 0xf6 | 0xfe => {
            (2, format!("{} ${n:02x}", ALU[y]))
        }
        _ => (1, format!("db ${op:02x}")),
    };
    Instruction {
        address,
        bytes,
        len,
        text,
    }
}

impl GameBoy {
    /// Disassembles `count` instructions starting at PC.
    pub fn disassemble(&self, count: usize) -> Vec<Instruction> {
        let mut address = self.cpu.pc;
        (0..count)
            .map(|_| {
                let line = disassemble(|a| self.bus.peek(a), address);
                address = address.wrapping_add(u16::from(line.len));
                line
            })
            .collect()
    }
}

/// Draws the 384 tiles of a VRAM bank, 16 per row, as 128×192 RGBA. `colors`
/// maps colour index to RGBA.
pub fn render_tile_atlas(ppu: &Ppu, bank: usize, colors: &[[u8; 4]; 4], out: &mut [u8]) {
    assert_eq!(out.len(), ATLAS_WIDTH * ATLAS_HEIGHT * 4);
    for (i, pixel) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % ATLAS_WIDTH, i / ATLAS_WIDTH);
        let tile = y / 8 * 16 + x / 8;
        let color = ppu.tile_pixel(bank, tile, (x % 8) as u8, (y % 8) as u8);
        pixel.copy_from_slice(&colors[usize::from(color)]);
    }
}

/// Sprites that overlap the screen, in OAM order.
pub fn active_sprites(ppu: &Ppu) -> Vec<Sprite> {
    let top = if ppu.tall_sprites() { 0 } else { 8 };
    ppu.oam
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .map(|(index, entry)| Sprite {
            index: index as u8,
            y: entry[0],
            x: entry[1],
            tile: entry[2],
            attributes: entry[3],
        })
        .filter(|s| s.y > top && s.y < 160 && s.x > 0 && s.x < 168)
        .collect()
}
