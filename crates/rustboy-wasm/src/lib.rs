//! WebAssembly interface: one console, plain C exports, no JS glue.
//!
//! Bulk data crosses through three buffers owned by this module. The host
//! writes requests into the input buffer and reads results from the output or
//! pixel buffers. Pointers are only valid until the next call, because any
//! call may reallocate or grow memory.

use rustboy_core::color;
use rustboy_core::debug::{ATLAS_HEIGHT, ATLAS_WIDTH, active_sprites, render_tile_atlas};
use rustboy_core::{GameBoy, Rewind, SCREEN_HEIGHT, SCREEN_WIDTH};
use rustboy_roms::HOMEBREW;
use std::cell::RefCell;
use std::fmt::Write;

/// Lines in the debugger's disassembly view.
const LISTING: usize = 14;
/// Ten seconds of rewind history at 60 FPS.
const REWIND_FRAMES: usize = 600;

struct Host {
    console: Option<GameBoy>,
    rewind: Rewind,
    color_corrected: bool,
    input: Vec<u8>,
    output: Vec<u8>,
    screen: Vec<u8>,
    atlas: Vec<u8>,
    palette: [[u8; 4]; 4],
}

thread_local! {
    static HOST: RefCell<Host> = RefCell::new(Host {
        console: None,
        rewind: Rewind::new(REWIND_FRAMES),
        color_corrected: true,
        input: Vec::new(),
        output: Vec::new(),
        screen: vec![0; SCREEN_WIDTH * SCREEN_HEIGHT * 4],
        atlas: vec![0; ATLAS_WIDTH * ATLAS_HEIGHT * 4],
        palette: [[255; 4], [170, 170, 170, 255], [85, 85, 85, 255], [0, 0, 0, 255]],
    });
}

fn host<T>(action: impl FnOnce(&mut Host) -> T) -> T {
    HOST.with_borrow_mut(action)
}

/// Runs `action` on the console, or returns the default without a cartridge.
fn console<T: Default>(action: impl FnOnce(&mut GameBoy) -> T) -> T {
    host(|host| host.console.as_mut().map(action).unwrap_or_default())
}

impl Host {
    fn respond(&mut self, data: impl Into<Vec<u8>>) -> usize {
        self.output = data.into();
        self.output.len()
    }
}

/// Sizes the input buffer for `len` bytes and returns where to write them.
#[unsafe(no_mangle)]
pub extern "C" fn input_buffer(len: usize) -> *mut u8 {
    host(|host| {
        host.input.clear();
        host.input.resize(len, 0);
        host.input.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn output_ptr() -> *const u8 {
    host(|host| host.output.as_ptr())
}

/// Puts a bundled cartridge image in the output buffer and returns its length,
/// or 0 when there is no such cartridge.
#[unsafe(no_mangle)]
pub extern "C" fn homebrew_rom(index: usize) -> usize {
    host(|host| {
        let rom = HOMEBREW.get(index).and_then(|game| game.build().ok());
        host.respond(rom.unwrap_or_default())
    })
}

/// Inserts the ROM in the input buffer. Returns 0 on success; otherwise the
/// length of an error message in the output buffer, with the previous
/// cartridge still running.
#[unsafe(no_mangle)]
pub extern "C" fn load_rom() -> usize {
    host(
        |host| match GameBoy::new(&std::mem::take(&mut host.input)) {
            Ok(console) => {
                host.rewind.clear();
                host.console = Some(console);
                0
            }
            Err(error) => host.respond(error.to_string()),
        },
    )
}

/// Describes the cartridge as JSON.
#[unsafe(no_mangle)]
pub extern "C" fn cartridge_info() -> usize {
    host(|host| {
        let json = host.console.as_ref().map(|gb| {
            let cart = &gb.bus.cart;
            format!(
                r#"{{"title":{},"mapper":"{:?}","battery":{},"color":{},"requiresColor":{},"checksumOk":{},"id":"{:08x}"}}"#,
                json_string(&cart.title()),
                cart.mapper(),
                cart.has_battery(),
                gb.bus.is_color(),
                cart.requires_color(),
                cart.header_checksum_ok(),
                cart.fingerprint(),
            )
        });
        host.respond(json.unwrap_or_default())
    })
}

/// Runs to the next VBlank; returns T-cycles.
#[unsafe(no_mangle)]
pub extern "C" fn run_frame() -> u32 {
    host(|host| {
        if let Some(gb) = &mut host.console {
            host.rewind.record(gb);
            gb.run_frame()
        } else {
            0
        }
    })
}

/// Steps back one frame from the rewind buffer. Returns 1 if a frame was restored.
#[unsafe(no_mangle)]
pub extern "C" fn rewind_frame() -> u32 {
    host(|host| {
        if let Some(gb) = &mut host.console {
            u32::from(host.rewind.step_back(gb))
        } else {
            0
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn rewind_len() -> usize {
    host(|host| host.rewind.len())
}

#[unsafe(no_mangle)]
pub extern "C" fn set_color_correction(on: u32) {
    host(|host| host.color_corrected = on != 0);
}

/// Runs one instruction; returns T-cycles.
#[unsafe(no_mangle)]
pub extern "C" fn step() -> u32 {
    console(GameBoy::step)
}

#[unsafe(no_mangle)]
pub extern "C" fn reset() {
    host(|host| {
        host.rewind.clear();
        if let Some(gb) = &mut host.console {
            gb.reset();
        }
    });
}

/// Bits 0-7: right, left, up, down, A, B, select, start.
#[unsafe(no_mangle)]
pub extern "C" fn set_buttons(mask: u8) {
    console(|gb| gb.set_buttons(mask));
}

/// Sets the four shades, lightest first, as 0xRRGGBB.
#[unsafe(no_mangle)]
pub extern "C" fn set_palette(c0: u32, c1: u32, c2: u32, c3: u32) {
    host(|host| {
        host.palette = [c0, c1, c2, c3].map(|color| {
            let [_, r, g, b] = color.to_be_bytes();
            [r, g, b, 255]
        });
    });
}

/// Draws the last frame as 160×144 RGBA.
#[unsafe(no_mangle)]
pub extern "C" fn render_screen() -> *const u8 {
    host(|host| {
        if let Some(gb) = &host.console {
            let pixels = host.screen.as_chunks_mut::<4>().0;
            if gb.bus.is_color() {
                let corrected = host.color_corrected;
                for (pixel, &raw) in pixels.iter_mut().zip(gb.framebuffer()) {
                    let [r, g, b] = color::to_rgb(raw, corrected);
                    *pixel = [r, g, b, 255];
                }
            } else {
                for (pixel, &shade) in pixels.iter_mut().zip(gb.framebuffer()) {
                    *pixel = host.palette[usize::from(shade & 3)];
                }
            }
        }
        host.screen.as_ptr()
    })
}

/// Draws the 384 VRAM tiles of bank 0 as 128×192 RGBA.
#[unsafe(no_mangle)]
pub extern "C" fn render_atlas() -> *const u8 {
    render_atlas_bank(0)
}

/// Draws the 384 VRAM tiles of `bank` (0 or 1 on CGB) as 128×192 RGBA.
#[unsafe(no_mangle)]
pub extern "C" fn render_atlas_bank(bank: usize) -> *const u8 {
    host(|host| {
        if let Some(gb) = &host.console {
            render_tile_atlas(&gb.bus.ppu, bank, &host.palette, &mut host.atlas);
        }
        host.atlas.as_ptr()
    })
}

/// Number of buffered audio values: interleaved stereo f32 at 44.1 kHz.
#[unsafe(no_mangle)]
pub extern "C" fn audio_len() -> usize {
    console(|gb| gb.bus.apu.samples().len())
}

#[unsafe(no_mangle)]
pub extern "C" fn audio_ptr() -> *const f32 {
    host(|host| {
        host.console
            .as_ref()
            .map_or(std::ptr::null(), |gb| gb.bus.apu.samples().as_ptr())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn clear_audio() {
    console(|gb| gb.bus.apu.clear_samples());
}

/// Snapshot of the machine; returns its length in the output buffer.
#[unsafe(no_mangle)]
pub extern "C" fn save_state() -> usize {
    host(|host| {
        let state = host.console.as_ref().map(GameBoy::save_state);
        host.respond(state.unwrap_or_default())
    })
}

/// Restores the snapshot in the input buffer. Returns 0 on success, otherwise
/// the length of an error message.
#[unsafe(no_mangle)]
pub extern "C" fn load_state() -> usize {
    host(|host| {
        let data = std::mem::take(&mut host.input);
        let error = match &mut host.console {
            Some(gb) => gb.load_state(&data).err().map(|error| error.to_string()),
            None => Some("no cartridge inserted".into()),
        };
        error.map_or(0, |message| host.respond(message))
    })
}

/// Battery RAM for persistence; 0 when the cartridge has no battery.
#[unsafe(no_mangle)]
pub extern "C" fn export_battery(unix_seconds: f64) -> usize {
    host(|host| {
        let save = host
            .console
            .as_ref()
            .and_then(|gb| gb.bus.cart.export_battery(unix_seconds as u64));
        host.respond(save.unwrap_or_default())
    })
}

/// Restores battery RAM from the input buffer; returns whether it fitted.
#[unsafe(no_mangle)]
pub extern "C" fn import_battery(unix_seconds: f64) -> bool {
    host(|host| {
        let data = std::mem::take(&mut host.input);
        host.console
            .as_mut()
            .is_some_and(|gb| gb.bus.cart.import_battery(&data, unix_seconds as u64))
    })
}

/// Registers, disassembly and sprites as JSON for the debugger.
#[unsafe(no_mangle)]
pub extern "C" fn inspect() -> usize {
    host(|host| {
        let json = host.console.as_ref().map(inspection);
        host.respond(json.unwrap_or_default())
    })
}

fn inspection(gb: &GameBoy) -> String {
    let (cpu, bus) = (&gb.cpu, &gb.bus);
    let status = if cpu.locked {
        "locked"
    } else if cpu.stopped {
        "stopped"
    } else if cpu.halted {
        "halted"
    } else {
        "running"
    };
    let mut json = format!(
        r#"{{"af":{},"bc":{},"de":{},"hl":{},"sp":{},"pc":{},"ime":{},"status":"{status}","cycles":{},"bank":{},"#,
        cpu.af(),
        cpu.bc(),
        cpu.de(),
        cpu.hl(),
        cpu.sp,
        cpu.pc,
        cpu.ime,
        bus.cycles(),
        bus.cart.rom_bank_at(0x4000),
    );
    for (name, addr) in [
        ("lcdc", 0xff40),
        ("stat", 0xff41),
        ("scy", 0xff42),
        ("scx", 0xff43),
        ("ly", 0xff44),
        ("lyc", 0xff45),
        ("div", 0xff04),
        ("tima", 0xff05),
        ("if", 0xff0f),
        ("ie", 0xffff),
    ] {
        let _ = write!(json, r#""{name}":{},"#, bus.peek(addr));
    }
    let code: Vec<String> = gb
        .disassemble(LISTING)
        .iter()
        .map(|line| {
            let bytes = &line.bytes[..usize::from(line.len)];
            format!(
                r#"{{"address":{},"bytes":{bytes:?},"text":"{}"}}"#,
                line.address, line.text
            )
        })
        .collect();
    let sprites: Vec<String> = active_sprites(&bus.ppu)
        .iter()
        .map(|s| {
            format!(
                r#"{{"index":{},"y":{},"x":{},"tile":{},"attributes":{}}}"#,
                s.index, s.y, s.x, s.tile, s.attributes
            )
        })
        .collect();
    let _ = write!(
        json,
        r#""channels":{:?},"code":[{}],"sprites":[{}]}}"#,
        bus.apu.channel_volumes(),
        code.join(","),
        sprites.join(",")
    );
    json
}

/// Quotes printable ASCII text.
fn json_string(text: &str) -> String {
    let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}
