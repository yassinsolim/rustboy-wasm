//! Four original homebrew cartridges, assembled from source in `asm/`.
//!
//! The header's logo area is left zero: it is Nintendo's trademark and only
//! the boot ROM checks it. The ROMs therefore run in emulators that start at
//! 0x0100, but not on an unmodified console.

pub mod asm;

use asm::AsmError;

/// Runtime shared by all games: start-up, VBlank, input, text and sound.
const COMMON: (&str, &str) = ("common.asm", include_str!("../asm/common.asm"));

#[derive(Debug, Clone, Copy)]
pub struct Homebrew {
    /// File name without extension.
    pub id: &'static str,
    /// Header title, at most 15 ASCII characters.
    pub title: &'static str,
    /// Needs a Game Boy Color.
    pub color: bool,
    source: &'static str,
}

pub const HOMEBREW: [Homebrew; 4] = [
    Homebrew {
        id: "star-breaker",
        title: "STAR BREAKER",
        color: false,
        source: include_str!("../asm/star-breaker.asm"),
    },
    Homebrew {
        id: "brick-blitz",
        title: "BRICK BLITZ",
        color: false,
        source: include_str!("../asm/brick-blitz.asm"),
    },
    Homebrew {
        id: "sprite-lab",
        title: "SPRITE LAB",
        color: false,
        source: include_str!("../asm/sprite-lab.asm"),
    },
    Homebrew {
        id: "prism-runner",
        title: "PRISM RUNNER",
        color: true,
        source: include_str!("../asm/prism-runner.asm"),
    },
];

impl Homebrew {
    pub fn file_name(&self) -> String {
        format!("{}.{}", self.id, if self.color { "gbc" } else { "gb" })
    }

    /// Assembles the 32 KiB cartridge image.
    pub fn build(&self) -> Result<Vec<u8>, AsmError> {
        let mut rom = asm::assemble(&[COMMON, (self.id, self.source)])?;
        write_header(&mut rom, self.title, self.color);
        Ok(rom)
    }
}

/// Fills in the title and both checksums of a 32 KiB ROM-only cartridge.
pub fn write_header(rom: &mut [u8], title: &str, color: bool) {
    assert!(title.is_ascii() && title.len() <= 15);
    rom[0x134..0x150].fill(0);
    rom[0x134..0x134 + title.len()].copy_from_slice(title.as_bytes());
    if color {
        rom[0x143] = 0xc0;
    }
    rom[0x14a] = 1; // sold outside Japan
    rom[0x14d] = rom[0x134..0x14d]
        .iter()
        .fold(0u8, |sum, &b| sum.wrapping_sub(b).wrapping_sub(1));
    let global = rom
        .iter()
        .fold(0u16, |sum, &b| sum.wrapping_add(u16::from(b)));
    rom[0x14e..0x150].copy_from_slice(&global.to_be_bytes());
}
