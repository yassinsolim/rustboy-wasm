//! Game Boy (DMG-01) and Game Boy Color (CGB) emulator core with no
//! dependencies and no host I/O.
//!
//! The CPU drives everything: each memory access or internal delay advances the
//! rest of the machine by one M-cycle (4 T-cycles) through [`mmu::Bus::tick`].

pub mod apu;
pub mod color;
pub mod cpu;
pub mod debug;
pub mod joypad;
pub mod mbc;
pub mod mmu;
pub mod ppu;
mod rewind;
mod state;
pub mod timer;

pub use apu::SAMPLE_RATE;
pub use cpu::Cpu;
pub use joypad::Button;
pub use mbc::{CartError, Cartridge};
pub use mmu::Bus;
pub use ppu::{SCREEN_HEIGHT, SCREEN_WIDTH};
pub use rewind::Rewind;
pub use state::StateError;

use state::{Reader, StateIo, Writer};

/// T-cycles per second.
pub const CLOCK_HZ: u32 = 4_194_304;
/// T-cycles per LCD frame (154 lines of 456 dots), about 59.73 Hz.
pub const FRAME_CYCLES: u32 = 70_224;

/// A whole console with a cartridge inserted.
#[derive(Clone)]
pub struct GameBoy {
    pub cpu: Cpu,
    pub bus: Bus,
}

impl GameBoy {
    /// Inserts `rom` into the console it was made for: a Game Boy Color when
    /// the header says it has colour features, otherwise a DMG. Starts in the
    /// state the boot ROM leaves behind.
    pub fn new(rom: &[u8]) -> Result<Self, CartError> {
        let cart = Cartridge::new(rom)?;
        let color = cart.supports_color();
        Ok(Self::power_on(cart, color))
    }

    /// Like [`GameBoy::new`], with the console chosen by the caller. A DMG game
    /// on a CGB gets the colour registers but no compatibility palettes.
    pub fn with_color(rom: &[u8], color: bool) -> Result<Self, CartError> {
        Ok(Self::power_on(Cartridge::new(rom)?, color))
    }

    fn power_on(cart: Cartridge, color: bool) -> Self {
        Self {
            cpu: if color {
                Cpu::post_boot_color()
            } else {
                Cpu::post_boot()
            },
            bus: Bus::new(cart, color),
        }
    }

    /// Restarts the game, keeping battery-backed cartridge RAM.
    pub fn reset(&mut self) {
        let mut cart = self.bus.cart.clone();
        cart.reset_mapper();
        *self = Self::power_on(cart, self.bus.is_color());
    }

    /// Runs one instruction or interrupt dispatch and returns its T-cycles.
    pub fn step(&mut self) -> u32 {
        self.cpu.step(&mut self.bus)
    }

    /// Runs until the next VBlank, or for one frame's worth of cycles while the
    /// LCD is off. Returns the T-cycles that passed.
    pub fn run_frame(&mut self) -> u32 {
        self.bus.ppu.frame_ready = false;
        let mut elapsed = 0;
        while elapsed < FRAME_CYCLES && !self.bus.ppu.frame_ready {
            elapsed += self.step();
        }
        elapsed
    }

    /// Sets all eight buttons at once; see [`Button`] for the bit order.
    pub fn set_buttons(&mut self, mask: u8) {
        self.bus.set_buttons(mask);
    }

    /// The last completed frame, 160×144 pixels. On a DMG they are shades
    /// (0 = lightest, 3 = darkest), on a CGB 15-bit colours for
    /// [`color::to_rgb`].
    pub fn framebuffer(&self) -> &[u16] {
        self.bus.ppu.framebuffer()
    }

    /// Serialises the full machine state, excluding the ROM itself.
    pub fn save_state(&self) -> Vec<u8> {
        let mut writer = Writer::new(self.bus.cart.fingerprint());
        // One `sync` routine serves both directions, and it needs `&mut`.
        self.clone().sync(&mut writer);
        writer.finish()
    }

    /// Restores a snapshot of the same ROM. On error the machine is unchanged.
    pub fn load_state(&mut self, data: &[u8]) -> Result<(), StateError> {
        let mut reader = Reader::new(data, self.bus.cart.fingerprint())?;
        let mut restored = self.clone();
        restored.sync(&mut reader);
        reader.finish()?;
        // Buttons are live host input, not part of the past.
        let buttons = self.bus.joypad.buttons();
        *self = restored;
        self.bus.set_buttons(buttons);
        Ok(())
    }

    fn sync(&mut self, io: &mut impl StateIo) {
        self.cpu.sync(io);
        self.bus.sync(io);
    }
}
