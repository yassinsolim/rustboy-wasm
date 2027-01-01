//! Game Boy (DMG-01) emulator core with no dependencies and no host I/O.
//!
//! The CPU drives everything: each memory access or internal delay advances the
//! rest of the machine by one M-cycle (4 T-cycles) through [`mmu::Bus::tick`].

pub mod apu;
pub mod cpu;
pub mod debug;
pub mod joypad;
pub mod mbc;
pub mod mmu;
pub mod ppu;
mod state;
pub mod timer;

pub use apu::SAMPLE_RATE;
pub use cpu::Cpu;
pub use joypad::Button;
pub use mbc::{CartError, Cartridge};
pub use mmu::Bus;
pub use ppu::{SCREEN_HEIGHT, SCREEN_WIDTH};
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
    /// Inserts `rom` and starts in the state the DMG boot ROM leaves behind.
    pub fn new(rom: &[u8]) -> Result<Self, CartError> {
        Ok(Self {
            cpu: Cpu::post_boot(),
            bus: Bus::new(Cartridge::new(rom)?),
        })
    }

    /// Restarts the game, keeping battery-backed cartridge RAM.
    pub fn reset(&mut self) {
        let mut cart = self.bus.cart.clone();
        cart.reset_mapper();
        self.cpu = Cpu::post_boot();
        self.bus = Bus::new(cart);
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

    /// The last completed frame as 160×144 DMG shades (0 = lightest, 3 = darkest).
    pub fn framebuffer(&self) -> &[u8] {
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
