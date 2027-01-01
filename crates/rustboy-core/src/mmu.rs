//! Memory map, interrupt flags, DMA, the CGB speed switch and the serial port.

use crate::apu::Apu;
use crate::joypad::Joypad;
use crate::mbc::Cartridge;
use crate::ppu::{Mode, Ppu};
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
const WRAM_BANK: usize = 0x1000;
/// Bytes per HDMA block.
const HDMA_BLOCK: u16 = 16;
/// T-cycles to copy one block, at either CPU speed.
const HDMA_BLOCK_CYCLES: u64 = 32;
/// T-cycles the CPU and the divider stand still while the speed changes.
const SPEED_SWITCH_CYCLES: u64 = 8200;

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

/// CGB VRAM DMA behind 0xFF51-0xFF55.
#[derive(Clone, Default)]
struct Hdma {
    source: u16,
    /// Offset into the mapped VRAM bank.
    target: u16,
    /// Blocks left minus one, 0x7F when finished.
    left: u8,
    /// A transfer that copies one block per HBlank is under way.
    active: bool,
    /// The current HBlank still owes its block.
    due: bool,
}

#[derive(Clone)]
pub struct Bus {
    cgb: bool,
    pub cart: Cartridge,
    pub ppu: Ppu,
    pub apu: Apu,
    pub joypad: Joypad,
    timer: Timer,
    /// Eight banks; DMG uses only the first two.
    wram: Box<[u8; 8 * WRAM_BANK]>,
    /// SVBK as written; 0 also selects bank 1.
    wram_bank: u8,
    hram: [u8; 0x7f],
    interrupt_flags: u8,
    interrupt_enable: u8,
    dma: Dma,
    hdma: Hdma,
    /// KEY1 bit 0: the next STOP changes the speed.
    speed_switch_armed: bool,
    /// In double speed, the first half of the current 4-dot step has passed.
    half_step: bool,
    infrared: u8,
    /// CGB registers 0xFF72-0xFF75, which do nothing.
    spare: [u8; 4],
    serial_data: u8,
    serial_control: u8,
    /// Bits still to shift out.
    serial_left: u8,
    /// Bytes sent over the link cable, for test ROMs. Not part of save states.
    pub serial_log: Vec<u8>,
    cycles: u64,
}

impl Bus {
    pub(crate) fn new(cart: Cartridge, cgb: bool) -> Self {
        Self {
            cgb,
            cart,
            ppu: Ppu::new(cgb),
            apu: Apu::new(cgb),
            joypad: Joypad::new(),
            timer: Timer::new(cgb),
            wram: Box::new([0; 8 * WRAM_BANK]),
            wram_bank: 0,
            hram: [0; 0x7f],
            interrupt_flags: interrupt::VBLANK,
            interrupt_enable: 0,
            dma: Dma {
                register: 0xff,
                source: 0,
                index: DMA_LENGTH,
                delay: 0,
            },
            hdma: Hdma {
                left: 0x7f,
                ..Hdma::default()
            },
            speed_switch_armed: false,
            half_step: false,
            infrared: 0,
            spare: [0; 4],
            serial_data: 0,
            serial_control: 0x7e,
            serial_left: 0,
            serial_log: Vec::new(),
            cycles: 0,
        }
    }

    /// T-cycles since power-on. One M-cycle is four, or two in double speed.
    pub fn cycles(&self) -> u64 {
        self.cycles
    }

    /// Whether the machine runs as a Game Boy Color.
    pub fn is_color(&self) -> bool {
        self.cgb
    }

    pub fn double_speed(&self) -> bool {
        self.timer.double_speed
    }

    /// WRAM bank mapped at 0xD000.
    pub fn wram_bank(&self) -> u8 {
        self.wram_bank.max(1)
    }

    /// Advances everything except the CPU by one M-cycle.
    pub(crate) fn tick(&mut self) {
        if self.timer.tick() {
            self.interrupt_flags |= interrupt::TIMER;
        }
        if self.timer.take_apu_edge() {
            self.apu.clock_sequencer();
        }
        self.tick_dma();
        self.tick_fixed_clock();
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

    /// Advances the parts that keep their pace in double speed: every other
    /// M-cycle there, so that the PPU always moves in steps of 4 dots.
    fn tick_fixed_clock(&mut self) {
        if self.timer.double_speed {
            self.cycles += 2;
            self.half_step = !self.half_step;
            if self.half_step {
                return;
            }
        } else {
            self.cycles += 4;
        }
        self.interrupt_flags |= self.ppu.tick();
        if self.ppu.take_hblank() && self.hdma.active {
            self.hdma.due = true;
        }
        self.apu.tick();
        self.cart.tick();
    }

    /// STOP with KEY1 armed. Returns false when no switch was requested.
    pub(crate) fn switch_speed(&mut self) -> bool {
        if !self.speed_switch_armed {
            return false;
        }
        self.speed_switch_armed = false;
        self.half_step = false;
        self.timer.double_speed = !self.timer.double_speed;
        let end = self.cycles + SPEED_SWITCH_CYCLES;
        while self.cycles < end {
            self.tick_fixed_clock();
        }
        true
    }

    /// Copies the block the current HBlank owes, if any, with the CPU stalled.
    pub(crate) fn run_hblank_dma(&mut self) {
        if std::mem::take(&mut self.hdma.due) {
            self.copy_hdma_block();
            self.hdma.active = self.hdma.left != 0x7f;
        }
    }

    fn copy_hdma_block(&mut self) {
        for _ in 0..HDMA_BLOCK {
            let value = match self.hdma.source {
                // VRAM cannot be its own source.
                0x8000..=0x9fff => 0xff,
                addr @ 0xe000.. => self.peek(addr - 0x4000),
                addr => self.peek(addr),
            };
            self.ppu.write_vram(self.hdma.target, value);
            self.hdma.source = self.hdma.source.wrapping_add(1);
            self.hdma.target = (self.hdma.target + 1) & 0x1fff;
        }
        self.hdma.left = self.hdma.left.wrapping_sub(1) & 0x7f;
        let end = self.cycles + HDMA_BLOCK_CYCLES;
        while self.cycles < end {
            self.tick();
        }
    }

    fn write_hdma(&mut self, addr: u16, value: u8) {
        let hdma = &mut self.hdma;
        let byte = u16::from(value);
        match addr {
            0xff51 => hdma.source = byte << 8 | hdma.source & 0xff,
            0xff52 => hdma.source = hdma.source & 0xff00 | byte & 0xf0,
            0xff53 => hdma.target = (byte & 0x1f) << 8 | hdma.target & 0xff,
            0xff54 => hdma.target = hdma.target & 0x1f00 | byte & 0xf0,
            _ if value & 0x80 != 0 => {
                hdma.left = value & 0x7f;
                hdma.active = true;
                // Started inside HBlank or with the LCD off, the first block
                // goes at once.
                hdma.due = self.ppu.stat_mode() == Mode::HBlank;
            }
            _ if hdma.active => {
                hdma.active = false;
                hdma.due = false;
            }
            _ => {
                hdma.left = value & 0x7f;
                for _ in 0..=hdma.left {
                    self.copy_hdma_block();
                }
            }
        }
    }

    fn wram_index(&self, addr: u16) -> usize {
        let offset = usize::from(addr) & (WRAM_BANK - 1);
        if addr & 0x1000 == 0 {
            offset
        } else {
            usize::from(self.wram_bank() & 7) * WRAM_BANK + offset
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
            0x8000..=0x9fff => self.ppu.read_vram(addr),
            0xa000..=0xbfff => self.cart.read_ram(addr),
            0xc000..=0xfdff => self.wram[self.wram_index(addr)],
            0xfe00..=0xfe9f => self.ppu.oam[usize::from(addr & 0xff)],
            0xfea0..=0xfeff => 0,
            0xff00 => self.joypad.read(),
            0xff01 => self.serial_data,
            0xff02 => self.serial_control | 0x7e,
            0xff04..=0xff07 => self.timer.read(addr),
            0xff0f => self.interrupt_flags | 0xe0,
            0xff10..=0xff3f => self.apu.read(addr),
            0xff46 => self.dma.register,
            0xff40..=0xff4b | 0xff4f | 0xff68..=0xff6b => self.ppu.read_register(addr),
            0xff4c..=0xff7f if self.cgb => self.read_color_register(addr),
            0xff80..=0xfffe => self.hram[usize::from(addr - 0xff80)],
            0xffff => self.interrupt_enable,
            _ => 0xff,
        }
    }

    fn read_color_register(&self, addr: u16) -> u8 {
        match addr {
            0xff4d => u8::from(self.double_speed()) << 7 | 0x7e | u8::from(self.speed_switch_armed),
            0xff55 => u8::from(!self.hdma.active) << 7 | self.hdma.left,
            // Bit 1 set: no infrared light is seen.
            0xff56 => self.infrared | 0x3e,
            0xff70 => self.wram_bank | 0xf8,
            0xff72..=0xff74 => self.spare[usize::from(addr - 0xff72)],
            0xff75 => self.spare[3] | 0x8f,
            0xff76 | 0xff77 => {
                let levels = self.apu.channel_levels();
                let pair = usize::from(addr - 0xff76) * 2;
                levels[pair] | levels[pair + 1] << 4
            }
            _ => 0xff,
        }
    }

    fn write_color_register(&mut self, addr: u16, value: u8) {
        match addr {
            0xff4d => self.speed_switch_armed = value & 1 != 0,
            0xff51..=0xff55 => self.write_hdma(addr, value),
            0xff56 => self.infrared = value & 0xc1,
            0xff70 => self.wram_bank = value & 7,
            0xff72..=0xff75 => self.spare[usize::from(addr - 0xff72)] = value,
            _ => {}
        }
    }

    /// Writes as the CPU does.
    pub fn write(&mut self, addr: u16, value: u8) {
        match addr {
            0x0000..=0x7fff => self.cart.write_rom(addr, value),
            0x8000..=0x9fff => {
                if !self.ppu.vram_write_locked() {
                    self.ppu.write_vram(addr, value);
                }
            }
            0xa000..=0xbfff => self.cart.write_ram(addr, value),
            0xc000..=0xfdff => {
                let index = self.wram_index(addr);
                self.wram[index] = value;
            }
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
            0xff40..=0xff4b | 0xff4f | 0xff68..=0xff6b => self.ppu.write_register(addr, value),
            0xff4c..=0xff7f if self.cgb => self.write_color_register(addr, value),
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
        io.u8(&mut self.wram_bank);
        io.bytes(&mut self.hram);
        io.u8(&mut self.interrupt_flags);
        io.u8(&mut self.interrupt_enable);
        io.u8(&mut self.dma.register);
        io.u16(&mut self.dma.source);
        io.u8(&mut self.dma.index);
        io.u8(&mut self.dma.delay);
        io.u16(&mut self.hdma.source);
        io.u16(&mut self.hdma.target);
        io.u8(&mut self.hdma.left);
        io.bool(&mut self.hdma.active);
        io.bool(&mut self.hdma.due);
        io.bool(&mut self.speed_switch_armed);
        io.bool(&mut self.half_step);
        io.u8(&mut self.infrared);
        io.bytes(&mut self.spare);
        io.u8(&mut self.serial_data);
        io.u8(&mut self.serial_control);
        io.u8(&mut self.serial_left);
        io.u64(&mut self.cycles);
    }
}
