//! Cartridge header, ROM/RAM banking (ROM-only, MBC1, MBC3 + RTC, MBC5) and
//! battery saves.

use crate::CLOCK_HZ;
use crate::state::{StateIo, fnv1a};
use std::fmt;

const ROM_BANK: usize = 0x4000;
const RAM_BANK: usize = 0x2000;
const HEADER_END: usize = 0x150;
const MAX_ROM: usize = 8 * 1024 * 1024;
/// Trailer used by common emulators for MBC3 saves: ten 32-bit clock registers
/// and a 64-bit Unix timestamp.
const RTC_TRAILER: usize = 48;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CartError {
    TooSmall,
    TooLarge,
    UnsupportedMapper(u8),
}

impl fmt::Display for CartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooSmall => f.write_str("file is too small to be a Game Boy ROM"),
            Self::TooLarge => f.write_str("file is larger than any Game Boy ROM (8 MiB)"),
            Self::UnsupportedMapper(kind) => {
                write!(f, "cartridge type ${kind:02X} is not supported")
            }
        }
    }
}

impl std::error::Error for CartError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mapper {
    RomOnly,
    Mbc1,
    Mbc3,
    Mbc5,
}

#[derive(Debug, Clone, Default)]
struct Rtc {
    /// Seconds, minutes, hours, day low, day high + halt + carry.
    regs: [u8; 5],
    latched: [u8; 5],
    latch_armed: bool,
    cycles: u32,
}

impl Rtc {
    const MASKS: [u8; 5] = [0x3f, 0x3f, 0x1f, 0xff, 0xc1];

    fn halted(&self) -> bool {
        self.regs[4] & 0x40 != 0
    }

    fn tick(&mut self) {
        if self.halted() {
            return;
        }
        self.cycles += 4;
        if self.cycles >= CLOCK_HZ {
            self.cycles = 0;
            self.add_second();
        }
    }

    fn add_second(&mut self) {
        // Out-of-range values count up to their bit width without carrying.
        for (i, limit) in [(0, 60), (1, 60), (2, 24)] {
            self.regs[i] = (self.regs[i] + 1) & Self::MASKS[i];
            if self.regs[i] != limit {
                return;
            }
            self.regs[i] = 0;
        }
        self.add_days(1);
    }

    fn add_days(&mut self, days: u64) {
        let total = u64::from(self.regs[3]) + u64::from(self.regs[4] & 1) * 256 + days;
        self.regs[3] = total as u8;
        self.regs[4] = self.regs[4] & 0xc0 | (total >> 8 & 1) as u8;
        if total > 511 {
            self.regs[4] |= 0x80;
        }
    }

    fn advance(&mut self, seconds: u64) {
        if self.halted() {
            return;
        }
        self.add_days(seconds / 86_400);
        for _ in 0..seconds % 86_400 {
            self.add_second();
        }
    }
}

#[derive(Clone)]
pub struct Cartridge {
    rom: Vec<u8>,
    fingerprint: u32,
    ram: Vec<u8>,
    mapper: Mapper,
    has_battery: bool,
    rtc: Option<Rtc>,
    ram_enabled: bool,
    rom_bank: u16,
    /// RAM bank, MBC1 upper bits, or MBC3 RTC register select.
    bank2: u8,
    mbc1_advanced: bool,
}

impl Cartridge {
    pub fn new(data: &[u8]) -> Result<Self, CartError> {
        if data.len() < HEADER_END {
            return Err(CartError::TooSmall);
        }
        if data.len() > MAX_ROM {
            return Err(CartError::TooLarge);
        }
        let kind = data[0x147];
        let mapper = match kind {
            0x00 | 0x08 | 0x09 => Mapper::RomOnly,
            0x01..=0x03 => Mapper::Mbc1,
            0x0f..=0x13 => Mapper::Mbc3,
            0x19..=0x1e => Mapper::Mbc5,
            _ => return Err(CartError::UnsupportedMapper(kind)),
        };
        let has_ram = matches!(
            kind,
            0x02 | 0x03 | 0x08 | 0x09 | 0x10 | 0x12 | 0x13 | 0x1a | 0x1b | 0x1d | 0x1e
        );
        let ram_size = match data[0x149] {
            _ if !has_ram => 0,
            1 => 0x800,
            2 => RAM_BANK,
            3 => 4 * RAM_BANK,
            4 => 16 * RAM_BANK,
            5 => 8 * RAM_BANK,
            _ => 0,
        };
        // A power-of-two bank count lets bank numbers wrap like address lines.
        let banks = data.len().div_ceil(ROM_BANK).next_power_of_two().max(2);
        let mut rom = data.to_vec();
        rom.resize(banks * ROM_BANK, 0xff);
        Ok(Self {
            fingerprint: fnv1a(&rom),
            rom,
            ram: vec![0; ram_size],
            mapper,
            has_battery: matches!(kind, 0x03 | 0x09 | 0x0f | 0x10 | 0x13 | 0x1b | 0x1e),
            rtc: matches!(kind, 0x0f | 0x10).then(Rtc::default),
            ram_enabled: false,
            rom_bank: 1,
            bank2: 0,
            mbc1_advanced: false,
        })
    }

    pub(crate) fn reset_mapper(&mut self) {
        self.ram_enabled = false;
        self.rom_bank = 1;
        self.bank2 = 0;
        self.mbc1_advanced = false;
    }

    pub fn mapper(&self) -> Mapper {
        self.mapper
    }

    pub fn has_battery(&self) -> bool {
        self.has_battery && (!self.ram.is_empty() || self.rtc.is_some())
    }

    /// Printable part of the header title.
    pub fn title(&self) -> String {
        // The last bytes double as CGB flag and manufacturer code.
        self.rom[0x134..0x143]
            .iter()
            .take_while(|&&b| b != 0)
            .filter(|b| b.is_ascii_graphic() || **b == b' ')
            .map(|&b| char::from(b))
            .collect::<String>()
            .trim()
            .to_owned()
    }

    /// Whether the game uses Game Boy Color features.
    pub fn supports_color(&self) -> bool {
        self.rom[0x143] & 0x80 != 0
    }

    /// Whether the game refuses to run on monochrome hardware.
    pub fn requires_color(&self) -> bool {
        self.rom[0x143] == 0xc0
    }

    pub fn header_checksum_ok(&self) -> bool {
        header_checksum(&self.rom) == self.rom[0x14d]
    }

    /// Identifies the ROM for saves and save states.
    pub fn fingerprint(&self) -> u32 {
        self.fingerprint
    }

    pub(crate) fn tick(&mut self) {
        if let Some(rtc) = &mut self.rtc {
            rtc.tick();
        }
    }

    pub(crate) fn read_rom(&self, addr: u16) -> u8 {
        let offset = usize::from(addr) & (ROM_BANK - 1);
        self.rom[self.rom_bank_at(addr) * ROM_BANK + offset]
    }

    /// ROM bank mapped at `addr` (below 0x8000).
    pub fn rom_bank_at(&self, addr: u16) -> usize {
        let high = usize::from(self.bank2) << 5;
        let bank = match (addr < 0x4000, self.mapper) {
            (true, Mapper::Mbc1) if self.mbc1_advanced => high,
            (true, _) => 0,
            (false, Mapper::RomOnly) => 1,
            (false, Mapper::Mbc1) => high | usize::from(self.rom_bank),
            (false, _) => usize::from(self.rom_bank),
        };
        bank & (self.rom.len() / ROM_BANK - 1)
    }

    pub(crate) fn write_rom(&mut self, addr: u16, value: u8) {
        match (self.mapper, addr >> 12) {
            (Mapper::RomOnly, _) => {}
            (_, 0..=1) => self.ram_enabled = value & 0x0f == 0x0a,
            (Mapper::Mbc1, 2..=3) => self.rom_bank = u16::from(value & 0x1f).max(1),
            (Mapper::Mbc1, 4..=5) => self.bank2 = value & 3,
            (Mapper::Mbc1, _) => self.mbc1_advanced = value & 1 != 0,
            (Mapper::Mbc3, 2..=3) => self.rom_bank = u16::from(value & 0x7f).max(1),
            (Mapper::Mbc3, 4..=5) => self.bank2 = value & 0x0f,
            (Mapper::Mbc3, _) => {
                if let Some(rtc) = &mut self.rtc {
                    if rtc.latch_armed && value == 1 {
                        rtc.latched = rtc.regs;
                    }
                    rtc.latch_armed = value == 0;
                }
            }
            (Mapper::Mbc5, 2) => self.rom_bank = self.rom_bank & 0x100 | u16::from(value),
            (Mapper::Mbc5, 3) => {
                self.rom_bank = self.rom_bank & 0xff | u16::from(value & 1) << 8;
            }
            (Mapper::Mbc5, 4..=5) => self.bank2 = value & 0x0f,
            (Mapper::Mbc5, _) => {}
        }
    }

    fn ram_index(&self, addr: u16) -> Option<usize> {
        if self.ram.is_empty() {
            return None;
        }
        let bank = match self.mapper {
            Mapper::RomOnly => 0,
            Mapper::Mbc1 if !self.mbc1_advanced => 0,
            _ => usize::from(self.bank2),
        };
        let offset = usize::from(addr) & (RAM_BANK - 1);
        Some((bank * RAM_BANK + offset) & (self.ram.len() - 1))
    }

    fn ram_open(&self) -> bool {
        self.ram_enabled || self.mapper == Mapper::RomOnly
    }

    fn rtc_register(&self) -> Option<usize> {
        (self.mapper == Mapper::Mbc3 && self.bank2 >= 8).then(|| usize::from(self.bank2 - 8))
    }

    pub(crate) fn read_ram(&self, addr: u16) -> u8 {
        if !self.ram_open() {
            return 0xff;
        }
        if let Some(reg) = self.rtc_register() {
            let latched = self.rtc.as_ref().map(|rtc| &rtc.latched);
            return latched.and_then(|l| l.get(reg)).copied().unwrap_or(0xff);
        }
        self.ram_index(addr).map_or(0xff, |i| self.ram[i])
    }

    pub(crate) fn write_ram(&mut self, addr: u16, value: u8) {
        if !self.ram_open() {
            return;
        }
        if let Some(reg) = self.rtc_register() {
            if let Some(rtc) = &mut self.rtc
                && let Some(slot) = rtc.regs.get_mut(reg)
            {
                *slot = value & Rtc::MASKS[reg];
                if reg == 0 {
                    rtc.cycles = 0;
                }
            }
            return;
        }
        if let Some(i) = self.ram_index(addr) {
            self.ram[i] = value;
        }
    }

    /// Battery-backed contents, or `None` when the cartridge has no battery.
    pub fn export_battery(&self, unix_now: u64) -> Option<Vec<u8>> {
        if !self.has_battery() {
            return None;
        }
        let mut out = self.ram.clone();
        if let Some(rtc) = &self.rtc {
            for reg in rtc.regs.iter().chain(&rtc.latched) {
                out.extend_from_slice(&u32::from(*reg).to_le_bytes());
            }
            out.extend_from_slice(&unix_now.to_le_bytes());
        }
        Some(out)
    }

    /// Loads a battery save, advancing the clock by the time since it was
    /// written. Returns false when the size does not fit this cartridge.
    pub fn import_battery(&mut self, data: &[u8], unix_now: u64) -> bool {
        if !self.has_battery() || data.len() < self.ram.len() {
            return false;
        }
        let (ram, trailer) = data.split_at(self.ram.len());
        match (&mut self.rtc, trailer.len()) {
            (_, 0) => {}
            (Some(rtc), RTC_TRAILER) => {
                for (i, word) in trailer[..40].as_chunks::<4>().0.iter().enumerate() {
                    let reg = word[0] & Rtc::MASKS[i % 5];
                    if i < 5 {
                        rtc.regs[i] = reg;
                    } else {
                        rtc.latched[i - 5] = reg;
                    }
                }
                let mut stamp = [0; 8];
                stamp.copy_from_slice(&trailer[40..]);
                rtc.advance(unix_now.saturating_sub(u64::from_le_bytes(stamp)));
            }
            _ => return false,
        }
        self.ram.copy_from_slice(ram);
        true
    }

    pub(crate) fn sync(&mut self, io: &mut impl StateIo) {
        io.bytes(&mut self.ram);
        io.bool(&mut self.ram_enabled);
        io.u16(&mut self.rom_bank);
        io.u8(&mut self.bank2);
        io.bool(&mut self.mbc1_advanced);
        if let Some(rtc) = &mut self.rtc {
            io.bytes(&mut rtc.regs);
            io.bytes(&mut rtc.latched);
            io.bool(&mut rtc.latch_armed);
            io.u32(&mut rtc.cycles);
        }
    }
}

/// Checksum the boot ROM verifies over 0x0134..=0x014C.
pub fn header_checksum(rom: &[u8]) -> u8 {
    rom[0x134..0x14d]
        .iter()
        .fold(0u8, |sum, &b| sum.wrapping_sub(b).wrapping_sub(1))
}
