mod common;

use common::{cartridge, machine, rom};
use rustboy_core::debug::{active_sprites, disassemble, render_tile_atlas};
use rustboy_core::{GameBoy, StateError};

fn text(bytes: &[u8]) -> (String, u8) {
    let line = disassemble(|a| bytes.get(usize::from(a)).copied().unwrap_or(0), 0);
    (line.text, line.len)
}

#[test]
fn disassembles_representative_instructions() {
    for (bytes, expected) in [
        (&[0x00][..], "nop"),
        (&[0x01, 0x34, 0x12], "ld bc, $1234"),
        (&[0x22], "ld [hl+], a"),
        (&[0x36, 0x7f], "ld [hl], $7f"),
        (&[0x18, 0xfe], "jr $0000"),
        (&[0x20, 0x05], "jr nz, $0007"),
        (&[0x9e], "sbc a, [hl]"),
        (&[0xcb, 0x7e], "bit 7, [hl]"),
        (&[0xcb, 0x37], "swap a"),
        (&[0xe0, 0x40], "ldh [$ff40], a"),
        (&[0xe8, 0xfe], "add sp, -$02"),
        (&[0xef], "rst $28"),
        (&[0xd3], "db $d3"),
    ] {
        assert_eq!(text(bytes), (expected.to_owned(), bytes.len() as u8));
    }
}

#[test]
fn disassembled_lengths_match_execution() {
    for op in 0..=255u8 {
        let (line, len) = text(&[op, 0, 0xc1]);
        let flow = ["j", "call", "ret", "rst", "db", "stop", "halt"];
        if flow.iter().any(|prefix| line.starts_with(prefix)) {
            continue;
        }
        let mut gb = machine(&[op, 0, 0xc1]);
        gb.step();
        assert_eq!(gb.cpu.pc - 0xc000, u16::from(len), "{line}");
    }
}

#[test]
fn listing_starts_at_pc_and_stays_aligned() {
    let gb = machine(&[0x01, 0x34, 0x12, 0x3e, 0x05, 0x76]);
    let lines = gb.disassemble(3);
    let addresses: Vec<u16> = lines.iter().map(|l| l.address).collect();
    assert_eq!(addresses, [0xc000, 0xc003, 0xc005]);
    assert_eq!(lines[2].text, "halt");
}

#[test]
fn tile_atlas_places_tiles_in_rows_of_16() {
    let mut gb = machine(&[]);
    gb.bus.write(0x8000 + 17 * 16, 0x80);
    gb.bus.write(0x8001 + 383 * 16 + 14, 0x01);
    let colors = [[0; 4], [1, 1, 1, 255], [2, 2, 2, 255], [3, 3, 3, 255]];
    let mut out = vec![9; 128 * 192 * 4];
    render_tile_atlas(&gb.bus.ppu, 0, &colors, &mut out);
    let at = |x: usize, y: usize| out[(y * 128 + x) * 4];
    assert_eq!((at(8, 8), at(127, 191)), (1, 2));
    assert_eq!(out.iter().filter(|&&b| b == 255).count(), 2);
}

#[test]
fn sprite_table_lists_only_visible_entries() {
    let mut gb = machine(&[]);
    for (i, (y, x)) in [(16, 8), (0, 8), (16, 0), (160, 8), (8, 8)]
        .into_iter()
        .enumerate()
    {
        gb.bus.write(0xfe00 + i as u16 * 4, y);
        gb.bus.write(0xfe01 + i as u16 * 4, x);
    }
    let visible = |gb: &GameBoy| -> Vec<u8> {
        active_sprites(&gb.bus.ppu)
            .iter()
            .map(|s| s.index)
            .collect()
    };
    assert_eq!(visible(&gb), [0]);
    gb.bus.write(0xff40, 0x04);
    assert_eq!(visible(&gb), [0, 4]);
}

// ---------------------------------------------------------------- save states

/// Fills work RAM with a counter forever, with sound and the LCD on.
fn busy() -> GameBoy {
    let code = [0x21, 0x00, 0xc0, 0x34, 0x7e, 0x23, 0xcb, 0xac, 0x18, 0xf9];
    GameBoy::new(&rom(0x10, 3, 4, &code)).unwrap()
}

#[test]
fn restored_state_continues_identically() {
    let mut gb = busy();
    for _ in 0..5 {
        gb.run_frame();
    }
    gb.step();
    let state = gb.save_state();
    let mut other = busy();
    other.load_state(&state).unwrap();
    for _ in 0..20_000 {
        assert_eq!(gb.step(), other.step());
    }
    assert!(gb.save_state() == other.save_state());
}

#[test]
fn load_state_keeps_live_buttons() {
    let mut gb = busy();
    gb.set_buttons(0x10);
    let state = gb.save_state();
    gb.set_buttons(0x02);
    gb.load_state(&state).unwrap();
    assert_eq!(gb.bus.joypad.buttons(), 0x02);
}

#[test]
fn bad_states_are_rejected_without_side_effects() {
    let mut gb = busy();
    gb.run_frame();
    let before = gb.save_state();
    let mut damaged = before.clone();
    damaged[500] ^= 1;
    for bad in [&[][..], &before[..before.len() - 1], &damaged] {
        assert_eq!(gb.load_state(bad), Err(StateError::Invalid));
    }
    let foreign = cartridge(0, 0, 2).save_state();
    assert_eq!(gb.load_state(&foreign), Err(StateError::WrongRom));
    assert!(gb.save_state() == before);
}
