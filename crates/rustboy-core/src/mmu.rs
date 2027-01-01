//! Memory map, interrupt flags, OAM DMA and the serial port.

use crate::apu::Apu;
use crate::joypad::Joypad;
use crate::mbc::Cartridge;
use crate::ppu::Ppu;
use crate::state::StateIo;
use crate::timer::Timer;

/// Interrupt bits in IF (0xFF0F) and IE (0xFFFF).
pub mod interrupt {
    pub const VBLANK: u8 = 0x01;
    pub const STAT: u8 = 0x02;
    pub const TIMER: u8 = 0x04;
    pub const SERIAL: u8 = 0x08;
    pub const JOYPAD: u8 = 0x10;
}

const DMA_LENGTH: u8 = 160;
const SERIAL_LOG_LIMIT: usize = 4096;

#[derive(Clone)]
struct Dma {
    /// Last value written to 0xFF46.
    register: u8,
    source: u16,
    /// Next byte to copy; `DMA_LENGTH` when idle.
    index: u8,
    /// Start-up M-cycles left for a newly written transfer.
    delay: u8,
}

#[derive(Clone)]
pub struct Bus {
    pub cart: Cartridge,
    pub ppu: Ppu,
    pub apu: Apu,
    pub joypad: Joypad,
    timer: Timer,
    wram: Box<[u8; 0x2000]>,
    hram: [u8; 0x7f],
    interrupt_flags: u8,
    interrupt_enable: u8,
    dma: Dma,
    serial_data: u8,
    serial_control: u8,
    /// Bits still to shift out.
    serial_left: u8,
    /// Bytes sent over the link cable, for test ROMs. Not part of save states.
    pub serial_log: Vec<u8>,
    cycles: u64,
}

impl Bus {
    pub(crate) fn new(cart: Cartridge) -> Self {
        Self {
            cart,
            ppu: Ppu::new(),
            apu: Apu::new(),
            joypad: Joypad::new(),
            timer: Timer::new(),
            wram: Box::new([0; 0x2000]),
            hram: [0; 0x7f],
            interrupt_flags: interrupt::VBLANK,
            interrupt_enable: 0,
            dma: Dma {
                register: 0xff,
                source: 0,
                index: DMA_LENGTH,
                delay: 0,
            },
            serial_data: 0,
            serial_control: 0x7e,
            serial_left: 0,
            serial_log: Vec::new(),
            cycles: 0,
        }
    }

    /// T-cycles since power-on.
    pub fn cycles(&self) -> u64 {
        self.cycles
    }

    /// Advances everything except the CPU by one M-cycle.
    pub(crate) fn tick(&mut self) {
        self.cycles += 4;
        if self.timer.tick() {
            self.interrupt_flags |= interrupt::TIMER;
        }
        if self.timer.take_apu_edge() {
            self.apu.clock_sequencer();
        }
        self.tick_dma();
        self.interrupt_flags |= self.ppu.tick();
        self.apu.tick();
        self.cart.tick();
        if self.timer.take_serial_edge() && self.serial_left > 0 {
            self.serial_left -= 1;
            // Nothing is plugged in, so the line reads as all ones.
            self.serial_data = self.serial_data << 1 | 1;
            if self.serial_left == 0 {
                self.serial_control &= 0x7f;
                self.interrupt_flags |= interrupt::SERIAL;
            }
        }
    }

    fn tick_dma(&mut self) {
        if self.dma.delay > 0 {
            self.dma.delay -= 1;
            if self.dma.delay == 0 {
                self.dma.source = u16::from(self.dma.register) << 8;
                self.dma.index = 0;
                return;
            }
        }
        if self.dma.index < DMA_LENGTH {
            let mut addr = self.dma.source + u16::from(self.dma.index);
            // The DMA unit sees work RAM echoed all the way to the top.
            if addr >= 0xe000 {
                addr -= 0x2000;
            }
            self.ppu.oam[usize::from(self.dma.index)] = self.peek(addr);
            self.dma.index += 1;
        }
    }

    pub(crate) fn pending_interrupts(&self) -> u8 {
        self.interrupt_flags & self.interrupt_enable & 0x1f
    }

    pub(crate) fn acknowledge_interrupt(&mut self, bit: u8) {
        self.interrupt_flags &= !bit;
    }

    pub(crate) fn set_buttons(&mut self, mask: u8) {
        if self.joypad.set_buttons(mask) {
            self.interrupt_flags |= interrupt::JOYPAD;
        }
    }

    /// Reads as the CPU sees it, including PPU and DMA lock-outs.
    pub fn read(&self, addr: u16) -> u8 {
        match addr {
            0x8000..=0x9fff if self.ppu.vram_read_locked() => 0xff,
            0xfe00..=0xfe9f if self.ppu.oam_read_locked() || self.dma.index < DMA_LENGTH => 0xff,
            _ => self.peek(addr),
        }
    }

    /// Reads without side effects or lock-outs, for DMA and the debugger.
    pub fn peek(&self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x7fff => self.cart.read_rom(addr),
            0x8000..=0x9fff => self.ppu.vram[usize::from(addr & 0x1fff)],
            0xa000..=0xbfff => self.cart.read_ram(addr),
            0xc000..=0xfdff => self.wram[usize::from(addr & 0x1fff)],
            0xfe00..=0xfe9f => self.ppu.oam[usize::from(addr & 0xff)],
            0xfea0..=0xfeff => 0,
            0xff00 => self.joypad.read(),
            0xff01 => self.serial_data,
            0xff02 => self.serial_control | 0x7e,
            0xff04..=0xff07 => self.timer.read(addr),
            0xff0f => self.interrupt_flags | 0xe0,
            0xff10..=0xff3f => self.apu.read(addr),
            0xff46 => self.dma.register,
            0xff40..=0xff4b => self.ppu.read_register(addr),
            0xff80..=0xfffe => self.hram[usize::from(addr - 0xff80)],
            0xffff => self.interrupt_enable,
            _ => 0xff,
        }
    }

    /// Writes as the CPU does.
    pub fn write(&mut self, addr: u16, value: u8) {
        match addr {
            0x0000..=0x7fff => self.cart.write_rom(addr, value),
            0x8000..=0x9fff => {
                if !self.ppu.vram_write_locked() {
                    self.ppu.vram[usize::from(addr & 0x1fff)] = value;
                }
            }
            0xa000..=0xbfff => self.cart.write_ram(addr, value),
            0xc000..=0xfdff => self.wram[usize::from(addr & 0x1fff)] = value,
            0xfe00..=0xfe9f => {
                if !self.ppu.oam_write_locked() && self.dma.index == DMA_LENGTH {
                    self.ppu.oam[usize::from(addr & 0xff)] = value;
                }
            }
            0xff00 => {
                if self.joypad.write(value) {
                    self.interrupt_flags |= interrupt::JOYPAD;
                }
            }
            0xff01 => self.serial_data = value,
            0xff02 => {
                self.serial_control = value;
                // With an external clock and no cable the transfer never ends.
                self.serial_left = if value & 0x81 == 0x81 { 8 } else { 0 };
                if self.serial_left > 0 && self.serial_log.len() < SERIAL_LOG_LIMIT {
                    self.serial_log.push(self.serial_data);
                }
            }
            0xff04..=0xff07 => {
                if self.timer.write(addr, value) {
                    self.interrupt_flags |= interrupt::TIMER;
                }
            }
            0xff0f => self.interrupt_flags = value & 0x1f,
            0xff10..=0xff3f => self.apu.write(addr, value),
            0xff46 => {
                self.dma.register = value;
                self.dma.delay = 2;
            }
            0xff40..=0xff4b => self.ppu.write_register(addr, value),
            0xff80..=0xfffe => self.hram[usize::from(addr - 0xff80)] = value,
            0xffff => self.interrupt_enable = value,
            _ => {}
        }
    }

    pub(crate) fn sync(&mut self, io: &mut impl StateIo) {
        self.cart.sync(io);
        self.ppu.sync(io);
        self.apu.sync(io);
        self.joypad.sync(io);
        self.timer.sync(io);
        io.bytes(&mut self.wram[..]);
        io.bytes(&mut self.hram);
        io.u8(&mut self.interrupt_flags);
        io.u8(&mut self.interrupt_enable);
        io.u8(&mut self.dma.register);
        io.u16(&mut self.dma.source);
        io.u8(&mut self.dma.index);
        io.u8(&mut self.dma.delay);
        io.u8(&mut self.serial_data);
        io.u8(&mut self.serial_control);
        io.u8(&mut self.serial_left);
        io.u64(&mut self.cycles);
    }
}
