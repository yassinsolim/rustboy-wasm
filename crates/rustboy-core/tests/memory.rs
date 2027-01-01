mod common;

use common::{cartridge, idle, machine, rom, run};
use rustboy_core::{Button, CartError, GameBoy};

const A: u8 = Button::A as u8;

fn bank(gb: &GameBoy, addr: u16) -> u16 {
    u16::from_le_bytes([gb.bus.read(addr), gb.bus.read(addr + 1)])
}

// ---------------------------------------------------------------- bus

#[test]
fn echo_ram_mirrors_work_ram() {
    let mut gb = machine(&[]);
    gb.bus.write(0xc123, 0x42);
    gb.bus.write(0xfdff, 0x24);
    assert_eq!((gb.bus.read(0xe123), gb.bus.read(0xddff)), (0x42, 0x24));
}

#[test]
fn unmapped_registers_read_as_ff() {
    let gb = machine(&[]);
    for addr in [0xff03, 0xff08, 0xff4c, 0xff7f, 0xa000] {
        assert_eq!(gb.bus.read(addr), 0xff, "{addr:04x}");
    }
}

#[test]
fn interrupt_flag_upper_bits_read_high() {
    let mut gb = machine(&[]);
    gb.bus.write(0xff0f, 0xff);
    assert_eq!(gb.bus.read(0xff0f), 0xff);
    gb.bus.write(0xff0f, 0x00);
    assert_eq!(gb.bus.read(0xff0f), 0xe0);
}

#[test]
fn oam_dma_copies_160_bytes_and_locks_oam() {
    let mut gb = machine(&[]);
    for i in 0..160 {
        gb.bus.write(0xc300 + i, i as u8 ^ 0xa5);
    }
    gb.bus.write(0xff46, 0xc3);
    idle(&mut gb, 8);
    assert_eq!(gb.bus.read(0xfe00), 0xff);
    gb.bus.write(0xfe9f, 0x11);
    idle(&mut gb, 640);
    for i in 0..160 {
        assert_eq!(gb.bus.read(0xfe00 + i), i as u8 ^ 0xa5, "byte {i}");
    }
    assert_eq!(gb.bus.read(0xff46), 0xc3);
}

// ---------------------------------------------------------------- timer

#[test]
fn divider_counts_every_256_cycles_and_resets_on_write() {
    let mut gb = machine(&[]);
    gb.bus.write(0xff04, 0x77);
    assert_eq!(gb.bus.read(0xff04), 0);
    idle(&mut gb, 252);
    assert_eq!(gb.bus.read(0xff04), 0);
    idle(&mut gb, 4);
    assert_eq!(gb.bus.read(0xff04), 1);
}

#[test]
fn timer_counts_at_all_four_rates() {
    for (select, period) in [(0, 1024), (1, 16), (2, 64), (3, 256)] {
        let mut gb = machine(&[]);
        gb.bus.write(0xff07, 4 | select);
        gb.bus.write(0xff04, 0);
        gb.bus.write(0xff05, 0);
        idle(&mut gb, 10 * period);
        assert_eq!(gb.bus.read(0xff05), 10, "TAC select {select}");
    }
}

#[test]
fn disabled_timer_stands_still() {
    let mut gb = machine(&[]);
    gb.bus.write(0xff07, 1);
    idle(&mut gb, 4096);
    assert_eq!(gb.bus.read(0xff05), 0);
}

#[test]
fn timer_overflow_reloads_tma_one_cycle_late() {
    let mut gb = machine(&[]);
    gb.bus.write(0xff07, 5);
    gb.bus.write(0xff04, 0);
    gb.bus.write(0xff05, 0xff);
    gb.bus.write(0xff06, 0xab);
    idle(&mut gb, 16);
    assert_eq!(gb.bus.read(0xff05), 0x00);
    assert_eq!(gb.bus.read(0xff0f) & 4, 0);
    idle(&mut gb, 4);
    assert_eq!(gb.bus.read(0xff05), 0xab);
    assert_eq!(gb.bus.read(0xff0f) & 4, 4);
}

#[test]
fn writing_tima_during_the_overflow_cycle_cancels_the_reload() {
    let mut gb = machine(&[]);
    gb.bus.write(0xff07, 5);
    gb.bus.write(0xff04, 0);
    gb.bus.write(0xff05, 0xff);
    gb.bus.write(0xff06, 0xab);
    idle(&mut gb, 16);
    gb.bus.write(0xff05, 0x12);
    idle(&mut gb, 4);
    assert_eq!(gb.bus.read(0xff05), 0x12);
    assert_eq!(gb.bus.read(0xff0f) & 4, 0);
}

#[test]
fn resetting_the_divider_can_clock_the_timer() {
    let mut gb = machine(&[]);
    gb.bus.write(0xff07, 5);
    gb.bus.write(0xff04, 0);
    gb.bus.write(0xff05, 0);
    idle(&mut gb, 8); // the watched divider bit is now high
    gb.bus.write(0xff04, 0);
    assert_eq!(gb.bus.read(0xff05), 1);
}

// ---------------------------------------------------------------- joypad, serial

#[test]
fn joypad_rows_are_selected_active_low() {
    let mut gb = machine(&[]);
    gb.set_buttons(Button::Left as u8 | Button::Start as u8);
    gb.bus.write(0xff00, 0x20);
    assert_eq!(gb.bus.read(0xff00), 0xed);
    gb.bus.write(0xff00, 0x10);
    assert_eq!(gb.bus.read(0xff00), 0xd7);
    gb.bus.write(0xff00, 0x30);
    assert_eq!(gb.bus.read(0xff00), 0xff);
}

#[test]
fn pressing_a_selected_button_requests_the_interrupt() {
    let mut gb = machine(&[]);
    gb.bus.write(0xff00, 0x20);
    gb.set_buttons(A);
    assert_eq!(gb.bus.read(0xff0f) & 0x10, 0);
    gb.bus.write(0xff00, 0x10);
    gb.bus.write(0xff0f, 0);
    gb.set_buttons(0);
    assert_eq!(gb.bus.read(0xff0f) & 0x10, 0);
    gb.set_buttons(A);
    assert_eq!(gb.bus.read(0xff0f) & 0x10, 0x10);
}

#[test]
fn serial_transfer_without_a_partner_receives_ff() {
    let mut gb = machine(&[]);
    gb.bus.write(0xff01, 0x41);
    gb.bus.write(0xff02, 0x81);
    idle(&mut gb, 3500);
    assert_eq!(gb.bus.read(0xff02) & 0x80, 0x80);
    idle(&mut gb, 700);
    assert_eq!(gb.bus.read(0xff02) & 0x80, 0);
    assert_eq!(gb.bus.read(0xff01), 0xff);
    assert_eq!(gb.bus.read(0xff0f) & 8, 8);
    assert_eq!(gb.bus.serial_log, [0x41]);
}

// ---------------------------------------------------------------- cartridges

#[test]
fn rejects_files_that_are_not_cartridges() {
    let error = |rom: &[u8]| GameBoy::new(rom).err();
    assert_eq!(error(&[]), Some(CartError::TooSmall));
    assert_eq!(error(&[0; 0x14f]), Some(CartError::TooSmall));
    assert_eq!(error(&vec![0; 9 << 20]), Some(CartError::TooLarge));
    assert_eq!(
        error(&rom(0xfc, 0, 2, &[])),
        Some(CartError::UnsupportedMapper(0xfc))
    );
}

#[test]
fn rom_only_cartridge_ignores_writes() {
    let mut gb = cartridge(0, 0, 2);
    gb.bus.write(0x2000, 5);
    gb.bus.write(0x4000, 0x99);
    assert_eq!(bank(&gb, 0x4000), 1);
}

#[test]
fn mbc1_switches_rom_banks_and_maps_0_to_1() {
    let mut gb = cartridge(1, 0, 128);
    for (low, high, expected) in [(0, 0, 1), (2, 0, 2), (0x1f, 0, 31), (0, 1, 33), (5, 3, 101)] {
        gb.bus.write(0x2000, low);
        gb.bus.write(0x4000, high);
        assert_eq!(bank(&gb, 0x4000), expected, "{high}:{low}");
    }
}

#[test]
fn mbc1_bank_numbers_wrap_to_the_rom_size() {
    let mut gb = cartridge(1, 0, 4);
    gb.bus.write(0x2000, 7);
    assert_eq!(bank(&gb, 0x4000), 3);
}

#[test]
fn mbc1_advanced_mode_banks_the_lower_half_and_ram() {
    let mut gb = cartridge(3, 3, 64);
    gb.bus.write(0x0000, 0x0a);
    gb.bus.write(0x6000, 1);
    for ram_bank in 0..4 {
        gb.bus.write(0x4000, ram_bank);
        gb.bus.write(0xa000, 0x10 + ram_bank);
    }
    gb.bus.write(0x4000, 1);
    assert_eq!(bank(&gb, 0x0000), 32);
    assert_eq!(gb.bus.read(0xa000), 0x11);
    gb.bus.write(0x6000, 0);
    assert_eq!(bank(&gb, 0x0000), 0);
    assert_eq!(gb.bus.read(0xa000), 0x10);
}

#[test]
fn cartridge_ram_needs_enabling() {
    for kind in [0x03, 0x13, 0x1b] {
        let mut gb = cartridge(kind, 2, 2);
        gb.bus.write(0xa000, 0x55);
        assert_eq!(gb.bus.read(0xa000), 0xff);
        gb.bus.write(0x0000, 0x0a);
        gb.bus.write(0xa000, 0x55);
        assert_eq!(gb.bus.read(0xa000), 0x55);
        gb.bus.write(0x0000, 0x00);
        assert_eq!(gb.bus.read(0xa000), 0xff, "type {kind:02x}");
    }
}

#[test]
fn mbc3_switches_seven_bit_rom_banks_and_ram() {
    let mut gb = cartridge(0x13, 3, 128);
    for (value, expected) in [(0, 1), (1, 1), (0x20, 32), (0x7f, 127)] {
        gb.bus.write(0x2000, value);
        assert_eq!(bank(&gb, 0x4000), expected);
    }
    gb.bus.write(0x0000, 0x0a);
    for b in 0..4 {
        gb.bus.write(0x4000, b);
        gb.bus.write(0xa000, b + 1);
    }
    gb.bus.write(0x4000, 2);
    assert_eq!(gb.bus.read(0xa000), 3);
}

#[test]
fn mbc3_clock_runs_latches_and_carries() {
    let mut gb = cartridge(0x10, 3, 2);
    gb.bus.write(0xff40, 0);
    gb.bus.write(0x0000, 0x0a);
    for (register, value) in [(8, 59), (9, 59), (10, 23), (11, 0xff), (12, 1)] {
        gb.bus.write(0x4000, register);
        gb.bus.write(0xa000, value);
    }
    idle(&mut gb, rustboy_core::CLOCK_HZ + 4);
    let clock = |gb: &mut GameBoy| {
        [8, 9, 10, 11, 12].map(|register| {
            gb.bus.write(0x4000, register);
            gb.bus.read(0xa000)
        })
    };
    gb.bus.write(0x6000, 0);
    gb.bus.write(0x6000, 1);
    // Day 511 wraps to 0 and sets the overflow bit.
    assert_eq!(clock(&mut gb), [0, 0, 0, 0, 0x80]);
    idle(&mut gb, rustboy_core::CLOCK_HZ);
    assert_eq!(clock(&mut gb)[0], 0, "reads stay latched");
}

#[test]
fn mbc5_has_nine_bank_bits_and_a_real_bank_0() {
    let mut gb = cartridge(0x19, 0, 512);
    for (low, high, expected) in [(0, 0, 0), (1, 0, 1), (0xff, 0, 255), (0x23, 1, 0x123)] {
        gb.bus.write(0x2000, low);
        gb.bus.write(0x3000, high);
        assert_eq!(bank(&gb, 0x4000), expected);
    }
}

#[test]
fn mbc5_banks_128k_of_ram() {
    let mut gb = cartridge(0x1b, 4, 2);
    gb.bus.write(0x0000, 0x0a);
    for b in 0..16 {
        gb.bus.write(0x4000, b);
        gb.bus.write(0xbfff, b * 3);
    }
    for b in 0..16 {
        gb.bus.write(0x4000, b);
        assert_eq!(gb.bus.read(0xbfff), b * 3);
    }
}

#[test]
fn battery_saves_roundtrip_only_when_the_cartridge_has_one() {
    let mut gb = cartridge(3, 2, 2);
    gb.bus.write(0x0000, 0x0a);
    gb.bus.write(0xa010, 0x77);
    let save = gb.bus.cart.export_battery(0).unwrap();
    assert_eq!(save.len(), 0x2000);

    let mut other = cartridge(3, 2, 2);
    assert!(other.bus.cart.import_battery(&save, 0));
    other.bus.write(0x0000, 0x0a);
    assert_eq!(other.bus.read(0xa010), 0x77);
    assert!(!other.bus.cart.import_battery(&save[1..], 0));
    assert!(cartridge(2, 2, 2).bus.cart.export_battery(0).is_none());
}

#[test]
fn clock_saves_catch_up_with_real_time() {
    let gb = cartridge(0x10, 2, 2);
    let save = gb.bus.cart.export_battery(1_000).unwrap();
    let mut later = cartridge(0x10, 2, 2);
    let elapsed = 2 * 86_400 + 3 * 3_600 + 4 * 60 + 5;
    assert!(later.bus.cart.import_battery(&save, 1_000 + elapsed));
    later.bus.write(0x0000, 0x0a);
    later.bus.write(0x6000, 0);
    later.bus.write(0x6000, 1);
    let clock = [8, 9, 10, 11].map(|register| {
        later.bus.write(0x4000, register);
        later.bus.read(0xa000)
    });
    assert_eq!(clock, [5, 4, 3, 2]);
}

#[test]
fn reset_keeps_battery_ram_but_restarts_the_cpu() {
    let mut gb = cartridge(3, 2, 2);
    gb.bus.write(0x0000, 0x0a);
    gb.bus.write(0xa000, 0x42);
    run(&mut gb, 100);
    gb.reset();
    assert_eq!(gb.cpu.pc, 0x0100);
    assert_eq!(gb.bus.read(0xa000), 0xff);
    gb.bus.write(0x0000, 0x0a);
    assert_eq!(gb.bus.read(0xa000), 0x42);
}

#[test]
fn title_stops_at_padding_and_drops_control_bytes() {
    let mut image = rom(0, 0, 2, &[]);
    image[0x134..0x13b].copy_from_slice(b"MY\x01GAME");
    let gb = GameBoy::new(&image).unwrap();
    assert_eq!(gb.bus.cart.title(), "MYGAME");
}
