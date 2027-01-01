//! Runs a ROM headless and writes a PPM screenshot, for quick visual checks:
//! `cargo run -p rustboy-roms --example shoot -- ROM OUT.ppm [FRAMES[:BUTTONS]]...`
//! where BUTTONS is a hex mask held for that many frames.

use rustboy_core::{GameBoy, color};
use std::io::Write;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (Some(rom), Some(out)) = (args.next(), args.next()) else {
        return Err("usage: shoot ROM OUT.ppm [FRAMES[:BUTTONS]]...".into());
    };
    let mut gb = GameBoy::new(&std::fs::read(rom)?)?;
    for step in args {
        let (frames, buttons) = step.split_once(':').unwrap_or((&step, "0"));
        gb.set_buttons(u8::from_str_radix(buttons, 16)?);
        for _ in 0..frames.parse()? {
            gb.run_frame();
            gb.bus.apu.clear_samples();
        }
    }
    let mut file = std::fs::File::create(out)?;
    writeln!(file, "P6 160 144 255")?;
    let pixels: Vec<u8> = gb
        .framebuffer()
        .iter()
        .flat_map(|&pixel| {
            if gb.bus.is_color() {
                color::to_rgb(pixel, false)
            } else {
                [255 - pixel as u8 * 85; 3]
            }
        })
        .collect();
    file.write_all(&pixels)?;
    if !gb.bus.serial_log.is_empty() {
        println!("{}", String::from_utf8_lossy(&gb.bus.serial_log));
    }
    println!("pc={:04x} locked={}", gb.cpu.pc, gb.cpu.locked);
    Ok(())
}
