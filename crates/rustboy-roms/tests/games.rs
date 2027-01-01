//! Boots every homebrew cartridge in the emulator and plays it.

use rustboy_core::mbc::header_checksum;
use rustboy_core::{Button, GameBoy, debug};
use rustboy_roms::HOMEBREW;
use std::collections::HashSet;

fn boot(id: &str) -> GameBoy {
    let game = HOMEBREW.iter().find(|game| game.id == id).unwrap();
    let mut gb = GameBoy::new(&game.build().unwrap()).unwrap();
    hold(&mut gb, 0, 60);
    gb
}

fn hold(gb: &mut GameBoy, buttons: u8, frames: usize) {
    gb.set_buttons(buttons);
    for _ in 0..frames {
        gb.run_frame();
        gb.bus.apu.clear_samples();
    }
}

fn tap(gb: &mut GameBoy, button: Button) {
    hold(gb, button as u8, 4);
    hold(gb, 0, 4);
}

fn start(id: &str) -> GameBoy {
    let mut gb = boot(id);
    tap(&mut gb, Button::Start);
    hold(&mut gb, 0, 60);
    gb
}

/// Text on a tile map; the font sits at its ASCII codes.
fn text(gb: &GameBoy, addr: u16, len: u16) -> String {
    (addr..addr + len)
        .map(|a| char::from(gb.bus.peek(a)))
        .collect()
}

/// X coordinate of a hardware sprite.
fn sprite_x(gb: &GameBoy, index: u16) -> u8 {
    gb.bus.peek(0xfe01 + index * 4)
}

#[test]
fn cartridges_have_clean_valid_headers() {
    for game in HOMEBREW {
        let rom = game.build().unwrap();
        assert_eq!(rom.len(), 0x8000);
        assert!(rom[0x104..0x134].iter().all(|&b| b == 0), "no logo data");
        assert_eq!(rom[0x14d], header_checksum(&rom));
        let sum = rom
            .iter()
            .enumerate()
            .filter(|(i, _)| !(0x14e..0x150).contains(i))
            .fold(0u16, |sum, (_, &b)| sum.wrapping_add(u16::from(b)));
        assert_eq!(rom[0x14e..0x150], sum.to_be_bytes());
        let gb = GameBoy::new(&rom).unwrap();
        assert_eq!(gb.bus.cart.title(), game.title);
    }
}

#[test]
fn committed_roms_match_their_source() {
    for game in HOMEBREW {
        let ext = if game.color { "gbc" } else { "gb" };
        let path = format!(
            "{}/../../roms/{}.{ext}",
            env!("CARGO_MANIFEST_DIR"),
            game.id
        );
        assert!(
            std::fs::read(&path).unwrap() == game.build().unwrap(),
            "{path} is stale; run `cargo run -p rustboy-roms --example export`"
        );
    }
}

#[test]
fn every_game_animates_for_300_frames() {
    for game in HOMEBREW {
        let mut gb = start(game.id);
        let mut frames = HashSet::new();
        for _ in 0..300 {
            hold(&mut gb, 0, 1);
            let shades: HashSet<u16> = gb.framebuffer().iter().copied().collect();
            assert!(shades.len() >= 3, "{}: blank frame", game.id);
            frames.insert(gb.framebuffer().to_vec());
        }
        // Brick Blitz stands still while the ball waits on the paddle.
        let expected = if game.id == "brick-blitz" { 1 } else { 100 };
        assert!(frames.len() >= expected, "{}: {}", game.id, frames.len());
        assert!(!gb.cpu.locked && !gb.cpu.stopped);
    }
}

#[test]
fn every_game_survives_random_input_for_a_minute() {
    for game in HOMEBREW {
        let mut gb = boot(game.id);
        let mut random = 0x2545_f491u32;
        for _ in 0..450 {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            hold(&mut gb, (random >> 8) as u8, 8);
            assert!(!gb.cpu.locked, "{} crashed", game.id);
            assert!(gb.cpu.sp > 0xdf00, "{} leaks stack", game.id);
        }
    }
}

#[test]
fn every_game_makes_sound() {
    for game in HOMEBREW {
        let mut gb = boot(game.id);
        let mut peak = 0f32;
        for _ in 0..120 {
            gb.run_frame();
            peak = gb
                .bus
                .apu
                .samples()
                .iter()
                .fold(peak, |p, s| p.max(s.abs()));
            gb.bus.apu.clear_samples();
        }
        assert!(peak > 0.02, "{}: peak {peak}", game.id);
    }
}

#[test]
fn games_finish_their_frame_work_in_time() {
    for game in HOMEBREW {
        let mut gb = start(game.id);
        // The main loop halts when it is done, so it must be asleep by VBlank.
        let mut late = 0;
        for frame in 0..600 {
            let fire = if frame % 16 < 8 { Button::A as u8 } else { 0 };
            hold(&mut gb, Button::Right as u8 | fire, 1);
            late += u32::from(!gb.cpu.halted);
        }
        assert!(late <= 6, "{}: {late} late frames", game.id);
    }
}

#[test]
fn star_breaker_ship_moves_and_stops_at_the_edges() {
    let mut gb = start("star-breaker");
    let middle = sprite_x(&gb, 0);
    hold(&mut gb, Button::Left as u8, 20);
    assert!(sprite_x(&gb, 0) < middle);
    hold(&mut gb, Button::Left as u8, 120);
    let left = sprite_x(&gb, 0);
    hold(&mut gb, Button::Right as u8, 240);
    let right = sprite_x(&gb, 0);
    assert!(
        left >= 8 && right <= 152 && right - left > 120,
        "{left}..{right}"
    );
}

#[test]
fn star_breaker_shots_destroy_aliens_and_score() {
    let mut gb = start("star-breaker");
    let score = |gb: &GameBoy| text(gb, 0x9c26, 6);
    assert_eq!(score(&gb), "000000");
    for _ in 0..6 {
        hold(&mut gb, Button::A as u8 | Button::Left as u8, 30);
        hold(&mut gb, Button::A as u8 | Button::Right as u8, 30);
    }
    assert!(
        score(&gb).parse::<u32>().unwrap() > 0,
        "score {}",
        score(&gb)
    );
}

#[test]
fn brick_blitz_paddle_moves_and_the_ball_breaks_bricks() {
    let mut gb = start("brick-blitz");
    let score = |gb: &GameBoy| text(gb, 0x9800, 6).parse::<u32>().unwrap();
    let (ball, paddle) = (sprite_x(&gb, 0), sprite_x(&gb, 1));
    hold(&mut gb, Button::Right as u8, 15);
    assert!(sprite_x(&gb, 1) > paddle);
    assert!(sprite_x(&gb, 0) > ball, "the ball rides on the paddle");
    tap(&mut gb, Button::A);
    hold(&mut gb, 0, 60);
    assert!(score(&gb) > 0);
}

#[test]
fn brick_blitz_loses_a_ball_when_the_paddle_misses() {
    let mut gb = start("brick-blitz");
    assert_eq!(text(&gb, 0x9813, 1), "3");
    tap(&mut gb, Button::A);
    hold(&mut gb, Button::Left as u8, 400);
    assert_eq!(text(&gb, 0x9813, 1), "2");
}

#[test]
fn brick_blitz_can_be_played_by_a_simple_bot() {
    let mut gb = start("brick-blitz");
    let level = |gb: &GameBoy| text(gb, 0x980b, 2);
    assert_eq!(level(&gb), "01");
    for frame in 0..30_000 {
        // Aim with a slowly moving offset so the ball keeps changing angle.
        let target = i32::from(sprite_x(&gb, 0)) - 9 + (frame / 97 % 15 - 7);
        let paddle = i32::from(sprite_x(&gb, 1));
        let mut buttons = Button::B as u8 | if frame % 8 < 4 { Button::A as u8 } else { 0 };
        if paddle + 1 < target {
            buttons |= Button::Right as u8;
        } else if paddle > target + 1 {
            buttons |= Button::Left as u8;
        }
        hold(&mut gb, buttons, 1);
        if level(&gb) == "02" {
            return;
        }
    }
    panic!("never cleared level 1; score {}", text(&gb, 0x9800, 6));
}

#[test]
fn sprite_lab_plays_all_four_channels() {
    let mut gb = boot("sprite-lab");
    tap(&mut gb, Button::Start); // stops the beat
    hold(&mut gb, 0, 240);
    for channel in 0..4 {
        let level = |gb: &mut GameBoy| {
            (0..200).fold(0, |peak, _| {
                (0..25).for_each(|_| {
                    gb.step();
                });
                peak.max(gb.bus.apu.channel_levels()[channel])
            })
        };
        assert_eq!(level(&mut gb), 0, "channel {} silent before", channel + 1);
        hold(&mut gb, Button::A as u8, 3);
        assert!(level(&mut gb) > 0, "channel {} plays", channel + 1);
        hold(&mut gb, 0, 240);
        tap(&mut gb, Button::Down);
    }
}

#[test]
fn sprite_lab_changes_notes_and_scrolls_in_parallax() {
    let mut gb = boot("sprite-lab");
    let row = |gb: &GameBoy| text(gb, 0x9c40, 20);
    let before = row(&gb);
    tap(&mut gb, Button::Right);
    assert_ne!(row(&gb), before);
    // Background layers, far to near.
    let scroll = |gb: &GameBoy| [0xff92, 0xff93, 0xff94].map(|a| gb.bus.peek(a));
    let start = scroll(&gb);
    hold(&mut gb, 0, 64);
    let end = scroll(&gb);
    let moved = [0, 1, 2].map(|i| end[i].wrapping_sub(start[i]));
    assert_eq!(moved, [8, 32, 64]);
    assert!(debug::active_sprites(&gb.bus.ppu).len() >= 8);
}
