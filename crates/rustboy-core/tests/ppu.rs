mod common;

use common::{idle, machine};
use rustboy_core::GameBoy;
use rustboy_core::ppu::Mode;

const LINE: u32 = 456;

/// LCD off, identity palettes, tile 1 solid colour 1, tile 2 solid colour 2,
/// tile 3 solid colour 3, tile 4 colour 3 only in its top-left pixel.
fn screen() -> GameBoy {
    let mut gb = machine(&[]);
    for (tile, low, high) in [(1, 0xff, 0), (2, 0, 0xff), (3, 0xff, 0xff)] {
        for row in 0..8 {
            gb.bus.write(0x8000 + tile * 16 + row * 2, low);
            gb.bus.write(0x8001 + tile * 16 + row * 2, high);
        }
    }
    gb.bus.write(0x8040, 0x80);
    gb.bus.write(0x8041, 0x80);
    for palette in [0xff47, 0xff48, 0xff49] {
        gb.bus.write(palette, 0xe4);
    }
    gb
}

fn sprite(gb: &mut GameBoy, index: u16, y: u8, x: u8, tile: u8, attributes: u8) {
    for (i, value) in [y, x, tile, attributes].into_iter().enumerate() {
        gb.bus.write(0xfe00 + index * 4 + i as u16, value);
    }
}

fn draw(gb: &mut GameBoy, lcdc: u8) {
    gb.bus.write(0xff40, lcdc);
    for _ in 0..2 {
        gb.cpu.pc = 0xd000;
        gb.cpu.ime = false;
        gb.bus.write(0xd000, 0x18); // jr -2
        gb.bus.write(0xd001, 0xfe);
        gb.run_frame();
    }
}

fn pixel(gb: &GameBoy, x: usize, y: usize) -> u8 {
    gb.framebuffer()[y * 160 + x] as u8
}

#[test]
fn a_frame_is_70224_cycles() {
    let mut gb = screen();
    draw(&mut gb, 0x91);
    let start = gb.bus.cycles();
    for _ in 0..60 {
        gb.run_frame();
    }
    let elapsed = gb.bus.cycles() - start;
    assert!(elapsed.abs_diff(60 * 70_224) <= 12, "{elapsed}");
}

#[test]
fn ly_counts_154_lines() {
    let mut gb = machine(&[]);
    gb.bus.write(0xff40, 0x80);
    let mut seen = Vec::new();
    for _ in 0..154 {
        idle(&mut gb, 200);
        seen.push(gb.bus.read(0xff44));
        idle(&mut gb, LINE - 200);
    }
    // The last line already reports 0.
    let expected: Vec<u8> = (0..153).chain([0]).collect();
    assert_eq!(seen, expected);
}

#[test]
fn modes_follow_oam_scan_drawing_hblank_vblank() {
    let mut gb = machine(&[]);
    gb.bus.write(0xff40, 0x80);
    idle(&mut gb, LINE + 40);
    assert_eq!(gb.bus.ppu.stat_mode(), Mode::OamScan);
    idle(&mut gb, 60);
    assert_eq!(gb.bus.ppu.stat_mode(), Mode::Drawing);
    assert_eq!(gb.bus.read(0xff41) & 3, 3);
    idle(&mut gb, 200);
    assert_eq!(gb.bus.ppu.stat_mode(), Mode::HBlank);
    idle(&mut gb, 143 * LINE);
    assert_eq!(gb.bus.ppu.stat_mode(), Mode::VBlank);
}

#[test]
fn video_memory_is_locked_while_drawing() {
    let mut gb = machine(&[]);
    gb.bus.write(0x8000, 0x12);
    gb.bus.write(0xff40, 0x80);
    idle(&mut gb, LINE + 120);
    gb.bus.write(0x8000, 0x34);
    gb.bus.write(0xfe00, 0x34);
    assert_eq!((gb.bus.read(0x8000), gb.bus.read(0xfe00)), (0xff, 0xff));
    idle(&mut gb, 200);
    assert_eq!((gb.bus.read(0x8000), gb.bus.read(0xfe00)), (0x12, 0x00));
}

#[test]
fn vblank_interrupt_fires_once_per_frame() {
    let mut gb = machine(&[]);
    gb.bus.write(0xff40, 0x80);
    idle(&mut gb, 143 * LINE);
    assert_eq!(gb.bus.read(0xff0f) & 1, 0);
    idle(&mut gb, LINE);
    assert_eq!(gb.bus.read(0xff0f) & 1, 1);
    gb.bus.write(0xff0f, 0);
    idle(&mut gb, 153 * LINE);
    assert_eq!(gb.bus.read(0xff0f) & 1, 0);
}

#[test]
fn lyc_match_sets_the_flag_and_interrupts() {
    let mut gb = machine(&[]);
    gb.bus.write(0xff45, 10);
    gb.bus.write(0xff41, 0x40);
    gb.bus.write(0xff40, 0x80);
    idle(&mut gb, 9 * LINE + 100);
    assert_eq!((gb.bus.read(0xff41) & 4, gb.bus.read(0xff0f) & 2), (0, 0));
    idle(&mut gb, LINE);
    assert_eq!((gb.bus.read(0xff41) & 4, gb.bus.read(0xff0f) & 2), (4, 2));
}

#[test]
fn hblank_interrupt_fires_every_visible_line() {
    let mut gb = machine(&[]);
    gb.bus.write(0xff41, 0x08);
    gb.bus.write(0xff40, 0x80);
    gb.bus.write(0xff0f, 0);
    idle(&mut gb, 40);
    gb.bus.write(0xff0f, 0);
    let mut count = 0;
    for _ in 0..154 * LINE / 4 {
        idle(&mut gb, 4);
        if gb.bus.read(0xff0f) & 2 != 0 {
            count += 1;
            gb.bus.write(0xff0f, 0);
        }
    }
    assert_eq!(count, 144);
}

#[test]
fn background_scrolls_and_wraps() {
    let mut gb = screen();
    gb.bus.write(0x9800, 3);
    gb.bus.write(0x9bff, 2); // bottom-right of the 256×256 map
    draw(&mut gb, 0x91);
    assert_eq!((pixel(&gb, 7, 7), pixel(&gb, 8, 0)), (3, 0));
    gb.bus.write(0xff40, 0);
    gb.bus.write(0xff42, 0xf8);
    gb.bus.write(0xff43, 0xfb);
    draw(&mut gb, 0x91);
    assert_eq!(pixel(&gb, 4, 0), 2);
    assert_eq!((pixel(&gb, 4, 8), pixel(&gb, 5, 8)), (0, 3));
}

#[test]
fn signed_tile_addressing_uses_the_9000_block() {
    let mut gb = screen();
    gb.bus.write(0x9010, 0xff);
    gb.bus.write(0x8ff1, 0xff); // high plane of tile -1 (0x8FF0)
    gb.bus.write(0x9800, 1);
    gb.bus.write(0x9801, 0xff);
    draw(&mut gb, 0x81);
    assert_eq!((pixel(&gb, 0, 0), pixel(&gb, 8, 0)), (1, 2));
}

#[test]
fn background_palette_maps_colours_to_shades() {
    let mut gb = screen();
    gb.bus.write(0x9800, 1);
    gb.bus.write(0xff47, 0b0000_1101);
    draw(&mut gb, 0x91);
    assert_eq!((pixel(&gb, 0, 0), pixel(&gb, 8, 0)), (3, 1));
}

#[test]
fn window_covers_the_background_from_wx_minus_7() {
    let mut gb = screen();
    for addr in 0x9c00..0xa000 {
        gb.bus.write(addr, 2);
    }
    gb.bus.write(0xff4a, 100);
    gb.bus.write(0xff4b, 87);
    draw(&mut gb, 0xf1);
    assert_eq!((pixel(&gb, 79, 100), pixel(&gb, 80, 100)), (0, 2));
    assert_eq!(pixel(&gb, 80, 99), 0);
}

#[test]
fn window_keeps_its_own_line_counter() {
    let mut gb = screen();
    gb.bus.write(0x9c00, 3); // only the first window row is filled
    gb.bus.write(0xff4a, 50);
    gb.bus.write(0xff4b, 7);
    draw(&mut gb, 0xf1);
    assert_eq!(
        (pixel(&gb, 0, 50), pixel(&gb, 0, 57), pixel(&gb, 0, 58)),
        (3, 3, 0)
    );
}

#[test]
fn sprites_flip_in_both_axes() {
    for (attributes, x, y) in [(0x00, 0, 0), (0x20, 7, 0), (0x40, 0, 7), (0x60, 7, 7)] {
        let mut gb = screen();
        sprite(&mut gb, 0, 16, 8, 4, attributes);
        draw(&mut gb, 0x93);
        let lit: Vec<usize> = (0..23040).filter(|&i| gb.framebuffer()[i] != 0).collect();
        assert_eq!(lit, [y * 160 + x], "attributes {attributes:02x}");
    }
}

#[test]
fn tall_sprites_use_an_even_odd_tile_pair() {
    let mut gb = screen();
    sprite(&mut gb, 0, 16, 8, 3, 0); // bit 0 of the tile is ignored: 2 then 3
    draw(&mut gb, 0x97);
    assert_eq!(
        (pixel(&gb, 0, 7), pixel(&gb, 0, 8), pixel(&gb, 0, 16)),
        (2, 3, 0)
    );
}

#[test]
fn sprites_choose_between_two_palettes() {
    let mut gb = screen();
    gb.bus.write(0xff48, 0b0000_0100);
    gb.bus.write(0xff49, 0b0000_1100);
    sprite(&mut gb, 0, 16, 8, 1, 0);
    sprite(&mut gb, 1, 16, 24, 1, 0x10);
    draw(&mut gb, 0x93);
    assert_eq!((pixel(&gb, 0, 0), pixel(&gb, 16, 0)), (1, 3));
}

#[test]
fn leftmost_sprite_wins_then_oam_order() {
    let mut gb = screen();
    sprite(&mut gb, 0, 16, 12, 1, 0);
    sprite(&mut gb, 1, 16, 8, 2, 0);
    sprite(&mut gb, 2, 16, 8, 3, 0);
    draw(&mut gb, 0x93);
    assert_eq!((pixel(&gb, 4, 0), pixel(&gb, 8, 0)), (2, 1));
}

#[test]
fn sprite_behind_background_shows_only_over_colour_0() {
    let mut gb = screen();
    gb.bus.write(0x9800, 1);
    sprite(&mut gb, 0, 16, 12, 3, 0x80);
    draw(&mut gb, 0x93);
    assert_eq!((pixel(&gb, 7, 0), pixel(&gb, 8, 0)), (1, 3));
}

#[test]
fn only_ten_sprites_fit_on_a_line() {
    let mut gb = screen();
    for i in 0..11 {
        sprite(&mut gb, i, 16, 8 + i as u8 * 10, 3, 0);
    }
    draw(&mut gb, 0x93);
    assert_eq!((pixel(&gb, 90, 0), pixel(&gb, 100, 0)), (3, 0));
}

#[test]
fn disabled_layers_are_blank() {
    let mut gb = screen();
    gb.bus.write(0x9800, 3);
    sprite(&mut gb, 0, 16, 28, 3, 0);
    draw(&mut gb, 0x92);
    assert_eq!((pixel(&gb, 0, 0), pixel(&gb, 20, 0)), (0, 3));
    gb.bus.write(0xff40, 0);
    draw(&mut gb, 0x91);
    assert_eq!((pixel(&gb, 0, 0), pixel(&gb, 20, 0)), (3, 0));
}

#[test]
fn turning_the_lcd_off_blanks_the_screen_and_ly() {
    let mut gb = screen();
    gb.bus.write(0x9800, 3);
    draw(&mut gb, 0x91);
    gb.bus.write(0xff40, 0x11);
    assert_eq!(gb.bus.read(0xff44), 0);
    assert!(gb.framebuffer().iter().all(|&shade| shade == 0));
    // The host still gets frames while the LCD is off.
    assert!(gb.run_frame() >= 70_224);
}
