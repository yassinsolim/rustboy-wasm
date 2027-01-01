//! Helpers shared by the integration tests.
#![allow(dead_code)]

use rustboy_core::GameBoy;

/// A cartridge image of `banks` 16 KiB banks; each bank starts with its number
/// (little-endian) except bank 0, which holds `code` at 0x0100.
pub fn rom(kind: u8, ram_code: u8, banks: usize, code: &[u8]) -> Vec<u8> {
    let mut rom = vec![0; banks * 0x4000];
    for bank in 1..banks {
        rom[bank * 0x4000..][..2].copy_from_slice(&(bank as u16).to_le_bytes());
    }
    rom[0x100..0x100 + code.len()].copy_from_slice(code);
    rom[0x147] = kind;
    rom[0x149] = ram_code;
    rom
}

pub fn cartridge(kind: u8, ram_code: u8, banks: usize) -> GameBoy {
    GameBoy::new(&rom(kind, ram_code, banks, &[])).unwrap()
}

/// A machine about to run `code` from work RAM, with the LCD off so that video
/// memory is always accessible, and no interrupt pending.
pub fn machine(code: &[u8]) -> GameBoy {
    let mut gb = cartridge(0, 0, 2);
    gb.bus.write(0xff40, 0);
    gb.bus.write(0xff0f, 0);
    for (addr, &byte) in (0xc000..).zip(code) {
        gb.bus.write(addr, byte);
    }
    gb.cpu.pc = 0xc000;
    gb
}

pub fn run(gb: &mut GameBoy, instructions: usize) -> u32 {
    (0..instructions).map(|_| gb.step()).sum()
}

/// Runs the NOPs that fill work RAM for `cycles` T-cycles.
pub fn idle(gb: &mut GameBoy, cycles: u32) {
    assert_eq!(cycles % 4, 0);
    for _ in 0..cycles / 4 {
        gb.cpu.pc = 0xd000;
        assert_eq!(gb.step(), 4);
    }
}
