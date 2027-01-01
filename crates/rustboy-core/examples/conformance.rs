//! Runs hardware test ROMs (blargg and mooneye conventions) and prints one
//! verdict per file. The ROMs are not part of this repository:
//! `cargo run --release -p rustboy-core --example conformance -- FILES...`
//! The header picks the console; `--dmg` and `--cgb` override it for the files
//! that follow.

use rustboy_core::GameBoy;

const FRAME_LIMIT: u32 = 60 * 60;

/// `Some(passed)` once the ROM has reported a result.
fn verdict(gb: &GameBoy) -> Option<bool> {
    let serial = String::from_utf8_lossy(&gb.bus.serial_log);
    if serial.contains("Passed") {
        return Some(true);
    }
    if serial.contains("Failed") {
        return Some(false);
    }
    // blargg's newer shell leaves a signature and status in cartridge RAM.
    if [0xa001, 0xa002, 0xa003].map(|a| gb.bus.peek(a)) == [0xde, 0xb0, 0x61] {
        let status = gb.bus.peek(0xa000);
        return (status != 0x80).then_some(status == 0);
    }
    // mooneye executes `ld b, b` with Fibonacci numbers in the registers, or
    // 0x42 in all of them after a failure.
    let registers = (gb.cpu.bc(), gb.cpu.de(), gb.cpu.hl());
    if gb.bus.peek(gb.cpu.pc) == 0x40 {
        return match registers {
            (0x0305, 0x080d, 0x1522) => Some(true),
            (0x4242, 0x4242, 0x4242) => Some(false),
            _ => None,
        };
    }
    None
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (mut passed, mut total) = (0, 0);
    let mut console = None;
    for path in std::env::args().skip(1) {
        match path.as_str() {
            "--dmg" => console = Some(false),
            "--cgb" => console = Some(true),
            _ => {}
        }
        if path.starts_with("--") {
            continue;
        }
        let rom = std::fs::read(&path)?;
        let mut gb = match console {
            Some(color) => GameBoy::with_color(&rom, color)?,
            None => GameBoy::new(&rom)?,
        };
        let mut result = None;
        'run: for _ in 0..FRAME_LIMIT {
            let frame_end = gb.bus.cycles() + u64::from(rustboy_core::FRAME_CYCLES);
            while gb.bus.cycles() < frame_end && !gb.cpu.stopped {
                gb.step();
                if gb.bus.peek(gb.cpu.pc) == 0x40 {
                    result = verdict(&gb);
                    if result.is_some() {
                        break 'run;
                    }
                }
            }
            result = verdict(&gb);
            if result.is_some() {
                break;
            }
        }
        total += 1;
        passed += u32::from(result == Some(true));
        let word = match result {
            Some(true) => "pass",
            Some(false) => "FAIL",
            None => "no result",
        };
        println!("{word:9} {path}");
    }
    println!("{passed}/{total}");
    Ok(())
}
