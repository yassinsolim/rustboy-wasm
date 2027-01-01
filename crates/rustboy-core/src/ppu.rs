//! Scanline PPU. Mode timing is dot-accurate to one M-cycle; pixels of a line
//! are composed at once when mode 3 ends.

use crate::color::PaletteRam;
use crate::mmu::interrupt;
use crate::state::StateIo;

pub const SCREEN_WIDTH: usize = 160;
pub const SCREEN_HEIGHT: usize = 144;
const PIXELS: usize = SCREEN_WIDTH * SCREEN_HEIGHT;
const VRAM_BANK: usize = 0x2000;
/// What a Game Boy Color shows while the LCD is off.
const WHITE: u16 = 0x7fff;
const DOTS_PER_LINE: u16 = 456;
const OAM_SCAN_DOTS: u16 = 80;
const LINES: u8 = 154;
const SPRITES_PER_LINE: usize = 10;

/// LCDC bits.
mod lcdc {
    pub const BG_ENABLE: u8 = 0x01;
    pub const OBJ_ENABLE: u8 = 0x02;
    pub const OBJ_TALL: u8 = 0x04;
    pub const BG_MAP: u8 = 0x08;
    pub const TILE_DATA: u8 = 0x10;
    pub const WINDOW_ENABLE: u8 = 0x20;
    pub const WINDOW_MAP: u8 = 0x40;
    pub const LCD_ENABLE: u8 = 0x80;
}

/// Attribute bits of sprites and, on CGB, of background map cells. The low
/// three bits are the CGB palette number.
pub mod attribute {
    /// CGB tile bank.
    pub const BANK: u8 = 0x08;
    /// DMG palette: OBP1 instead of OBP0.
    pub const PALETTE: u8 = 0x10;
    pub const FLIP_X: u8 = 0x20;
    pub const FLIP_Y: u8 = 0x40;
    /// Background colours 1-3 cover the sprite.
    pub const BEHIND_BG: u8 = 0x80;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Mode {
    HBlank = 0,
    VBlank = 1,
    OamScan = 2,
    Drawing = 3,
}

/// One composed background line, before sprites.
struct Line {
    colors: [u8; SCREEN_WIDTH],
    /// CGB map attributes of each pixel; zero on DMG.
    attributes: [u8; SCREEN_WIDTH],
}

#[derive(Clone)]
pub struct Ppu {
    cgb: bool,
    /// Two banks; DMG uses only the first.
    vram: Box<[u8; 2 * VRAM_BANK]>,
    vram_bank: u8,
    pub bg_palettes: PaletteRam,
    pub obj_palettes: PaletteRam,
    pub oam: [u8; 0xa0],
    pub lcdc: u8,
    /// Interrupt-select bits 3-6 of STAT.
    stat_select: u8,
    scy: u8,
    scx: u8,
    /// Visible LY; reads 0 for most of line 153.
    pub ly: u8,
    lyc: u8,
    /// LY = LYC as of the last comparison; frozen while the LCD is off.
    coincidence: bool,
    pub bgp: u8,
    pub obp0: u8,
    pub obp1: u8,
    wy: u8,
    wx: u8,
    mode: Mode,
    /// Mode as STAT and the memory locks see it: one M-cycle behind `mode`.
    visible_mode: Mode,
    line: u8,
    dot: u16,
    /// Dot at which mode 3 starts on this line.
    drawing_start: u16,
    drawing_dots: u16,
    window_line: u8,
    window_triggered: bool,
    /// The STAT interrupt fires when this OR of all sources rises.
    stat_line: bool,
    pending: u8,
    hblank_started: bool,
    back: Box<[u16; PIXELS]>,
    front: Box<[u16; PIXELS]>,
    /// Set at every VBlank; the host clears it.
    pub frame_ready: bool,
}

impl Ppu {
    pub(crate) fn new(cgb: bool) -> Self {
        let blank = if cgb { WHITE } else { 0 };
        Self {
            cgb,
            vram: Box::new([0; 2 * VRAM_BANK]),
            vram_bank: 0,
            bg_palettes: PaletteRam::new(),
            obj_palettes: PaletteRam::new(),
            oam: [0; 0xa0],
            lcdc: 0x91,
            stat_select: 0,
            scy: 0,
            scx: 0,
            ly: 0,
            lyc: 0,
            coincidence: true,
            bgp: 0xfc,
            obp0: 0xff,
            obp1: 0xff,
            wy: 0,
            wx: 0,
            mode: Mode::VBlank,
            visible_mode: Mode::VBlank,
            line: LINES - 1,
            dot: DOTS_PER_LINE - 56,
            drawing_start: OAM_SCAN_DOTS,
            drawing_dots: 172,
            window_line: 0,
            window_triggered: false,
            stat_line: false,
            pending: 0,
            hblank_started: false,
            back: Box::new([blank; PIXELS]),
            front: Box::new([blank; PIXELS]),
            frame_ready: false,
        }
    }

    /// See [`crate::GameBoy::framebuffer`].
    pub fn framebuffer(&self) -> &[u16] {
        &self.front[..]
    }

    /// The VRAM bank mapped for the CPU.
    pub fn vram_bank(&self) -> u8 {
        self.vram_bank
    }

    fn vram_index(&self, addr: u16) -> usize {
        usize::from(self.vram_bank & 1) * VRAM_BANK + usize::from(addr & 0x1fff)
    }

    pub(crate) fn read_vram(&self, addr: u16) -> u8 {
        self.vram[self.vram_index(addr)]
    }

    pub(crate) fn write_vram(&mut self, addr: u16, value: u8) {
        self.vram[self.vram_index(addr)] = value;
    }

    /// Whether mode 0 was entered since the last call.
    pub(crate) fn take_hblank(&mut self) -> bool {
        std::mem::take(&mut self.hblank_started)
    }

    /// The mode STAT reports.
    pub fn stat_mode(&self) -> Mode {
        self.visible_mode
    }

    pub fn lcd_enabled(&self) -> bool {
        self.lcdc & lcdc::LCD_ENABLE != 0
    }

    pub fn tall_sprites(&self) -> bool {
        self.lcdc & lcdc::OBJ_TALL != 0
    }

    // Reads are locked out as soon as a mode starts, writes one M-cycle later;
    // OAM also opens to writes for one M-cycle between modes 2 and 3.
    pub(crate) fn vram_read_locked(&self) -> bool {
        self.mode == Mode::Drawing || self.visible_mode == Mode::Drawing
    }

    pub(crate) fn vram_write_locked(&self) -> bool {
        self.visible_mode == Mode::Drawing
    }

    pub(crate) fn oam_read_locked(&self) -> bool {
        self.mode == Mode::OamScan || matches!(self.visible_mode, Mode::OamScan | Mode::Drawing)
    }

    pub(crate) fn oam_write_locked(&self) -> bool {
        self.visible_mode == Mode::Drawing
            || (self.mode == Mode::OamScan && self.visible_mode == Mode::OamScan)
    }

    /// Advances one M-cycle (4 dots) and returns interrupt bits to request.
    pub(crate) fn tick(&mut self) -> u8 {
        if self.lcd_enabled() {
            self.visible_mode = self.mode;
            self.dot += 4;
            if self.dot >= DOTS_PER_LINE {
                self.dot = 0;
                self.start_line();
            } else if self.line == LINES - 1 {
                self.ly = 0;
            } else if self.line < SCREEN_HEIGHT as u8 {
                if self.dot == self.drawing_start {
                    self.start_drawing();
                } else if self.dot == self.drawing_start + self.drawing_dots {
                    self.render_line();
                    self.mode = Mode::HBlank;
                    self.hblank_started = true;
                }
            }
            self.update_stat_line();
        }
        std::mem::take(&mut self.pending)
    }

    fn start_line(&mut self) {
        self.line += 1;
        if self.line >= LINES {
            self.line = 0;
            self.window_line = 0;
            self.window_triggered = false;
        }
        self.ly = self.line;
        if self.line == SCREEN_HEIGHT as u8 {
            self.mode = Mode::VBlank;
            self.pending |= interrupt::VBLANK;
            // The OAM source also fires on the first VBlank line.
            if self.stat_select & 0x20 != 0 && !self.stat_line {
                self.pending |= interrupt::STAT;
            }
            std::mem::swap(&mut self.front, &mut self.back);
            self.frame_ready = true;
        } else if self.line < SCREEN_HEIGHT as u8 {
            self.mode = Mode::OamScan;
            self.drawing_start = OAM_SCAN_DOTS;
        }
    }

    fn start_drawing(&mut self) {
        self.mode = Mode::Drawing;
        self.window_triggered |= self.ly == self.wy;
        // Fine scroll, the window and each sprite stall the pixel pipeline.
        let mut dots = 172 + u16::from(self.scx & 7).next_multiple_of(4);
        if self.window_visible() {
            dots += 8;
        }
        if self.lcdc & lcdc::OBJ_ENABLE != 0 {
            dots += self.sprite_stall() & !3;
        }
        self.drawing_dots = dots;
    }

    /// Dots spent fetching sprites: 6 each, plus the wait for the background
    /// fetcher, which only the first sprite over a given tile pays.
    fn sprite_stall(&self) -> u16 {
        let (found, count) = self.sprites_on_line();
        let mut tiles_seen = 0u32;
        let mut dots = 0;
        for &offset in &found[..count] {
            let x = self.oam[usize::from(offset) + 1];
            if x >= 168 {
                continue;
            }
            let position = u16::from(x) + u16::from(self.scx & 7);
            let tile = 1 << (position / 8);
            dots += 6;
            if tiles_seen & tile == 0 {
                tiles_seen |= tile;
                dots += 5 - (position % 8).min(5);
            }
        }
        dots
    }

    fn update_stat_line(&mut self) {
        // The comparator sees no line number while LY is changing.
        let changing = self.dot == 0 && self.line != 0;
        self.coincidence = self.ly == self.lyc && !changing;
        let sources = match self.mode {
            Mode::HBlank => 0x08,
            Mode::VBlank => 0x10,
            Mode::OamScan => 0x20,
            Mode::Drawing => 0,
        } | u8::from(self.coincidence) << 6;
        let level = sources & self.stat_select != 0;
        if level && !self.stat_line {
            self.pending |= interrupt::STAT;
        }
        self.stat_line = level;
    }

    pub(crate) fn read_register(&self, addr: u16) -> u8 {
        match addr {
            0xff40 => self.lcdc,
            0xff41 => {
                let coincidence = u8::from(self.coincidence) << 2;
                0x80 | self.stat_select | coincidence | self.visible_mode as u8
            }
            0xff42 => self.scy,
            0xff43 => self.scx,
            0xff44 => self.ly,
            0xff45 => self.lyc,
            0xff47 => self.bgp,
            0xff48 => self.obp0,
            0xff49 => self.obp1,
            0xff4a => self.wy,
            0xff4b => self.wx,
            0xff4f if self.cgb => self.vram_bank | 0xfe,
            0xff68 if self.cgb => self.bg_palettes.read_index(),
            0xff6a if self.cgb => self.obj_palettes.read_index(),
            0xff69 if self.cgb && !self.vram_read_locked() => self.bg_palettes.read_data(),
            0xff6b if self.cgb && !self.vram_read_locked() => self.obj_palettes.read_data(),
            _ => 0xff,
        }
    }

    pub(crate) fn write_register(&mut self, addr: u16, value: u8) {
        match addr {
            0xff40 => self.write_lcdc(value),
            0xff41 => {
                self.stat_select = value & 0x78;
                if self.lcd_enabled() {
                    self.update_stat_line();
                }
            }
            0xff42 => self.scy = value,
            0xff43 => self.scx = value,
            0xff45 => {
                self.lyc = value;
                if self.lcd_enabled() {
                    self.update_stat_line();
                }
            }
            0xff47 => self.bgp = value,
            0xff48 => self.obp0 = value,
            0xff49 => self.obp1 = value,
            0xff4a => self.wy = value,
            0xff4b => self.wx = value,
            0xff4f if self.cgb => self.vram_bank = value & 1,
            0xff68 if self.cgb => self.bg_palettes.write_index(value),
            0xff6a if self.cgb => self.obj_palettes.write_index(value),
            0xff69 if self.cgb => {
                let locked = self.vram_write_locked();
                self.bg_palettes.write_data(value, locked);
            }
            0xff6b if self.cgb => {
                let locked = self.vram_write_locked();
                self.obj_palettes.write_data(value, locked);
            }
            _ => {}
        }
    }

    fn write_lcdc(&mut self, value: u8) {
        let was_on = self.lcd_enabled();
        self.lcdc = value;
        if was_on && !self.lcd_enabled() {
            self.mode = Mode::HBlank;
            self.visible_mode = Mode::HBlank;
            self.ly = 0;
            self.stat_line = self.coincidence && self.stat_select & 0x40 != 0;
            self.blank();
        } else if !was_on && self.lcd_enabled() {
            // The first line after power-on skips the OAM scan: mode 0 is
            // reported until drawing starts.
            self.line = 0;
            self.ly = 0;
            self.dot = 4;
            self.drawing_start = OAM_SCAN_DOTS;
            self.window_line = 0;
            self.window_triggered = false;
            self.update_stat_line();
        }
    }

    pub(crate) fn blank(&mut self) {
        self.front.fill(if self.cgb { WHITE } else { 0 });
    }

    fn window_visible(&self) -> bool {
        self.lcdc & lcdc::WINDOW_ENABLE != 0
            && self.background_enabled()
            && self.window_triggered
            && self.wx <= 166
    }

    /// On CGB, LCDC bit 0 only controls priority; see `render_sprites`.
    fn background_enabled(&self) -> bool {
        self.cgb || self.lcdc & lcdc::BG_ENABLE != 0
    }

    /// OAM offsets of the first ten sprites overlapping the line.
    fn sprites_on_line(&self) -> ([u8; SPRITES_PER_LINE], usize) {
        let height = if self.tall_sprites() { 16 } else { 8 };
        let mut found = [0; SPRITES_PER_LINE];
        let mut count = 0;
        for offset in (0..0xa0).step_by(4) {
            let row = (self.line + 16).wrapping_sub(self.oam[offset]);
            if row < height {
                found[count] = offset as u8;
                count += 1;
                if count == SPRITES_PER_LINE {
                    break;
                }
            }
        }
        (found, count)
    }

    fn render_line(&mut self) {
        let mut line = Line {
            colors: [0; SCREEN_WIDTH],
            attributes: [0; SCREEN_WIDTH],
        };
        if self.background_enabled() {
            self.render_background(&mut line);
        }
        let mut pixels = [0u16; SCREEN_WIDTH];
        for (x, pixel) in pixels.iter_mut().enumerate() {
            *pixel = if self.cgb {
                self.bg_palettes.color(line.attributes[x], line.colors[x])
            } else {
                u16::from(shade(self.bgp, line.colors[x]))
            };
        }
        if self.lcdc & lcdc::OBJ_ENABLE != 0 {
            self.render_sprites(&line, &mut pixels);
        }
        let start = usize::from(self.line) * SCREEN_WIDTH;
        self.back[start..start + SCREEN_WIDTH].copy_from_slice(&pixels);
    }

    fn render_background(&mut self, line: &mut Line) {
        let window_start = if self.window_visible() {
            usize::from(self.wx.saturating_sub(7))
        } else {
            SCREEN_WIDTH
        };
        let y = self.line.wrapping_add(self.scy);
        let map = self.lcdc & lcdc::BG_MAP != 0;
        for x in 0..window_start {
            let map_x = (x as u8).wrapping_add(self.scx);
            (line.colors[x], line.attributes[x]) = self.map_pixel(map, map_x, y);
        }
        if window_start < SCREEN_WIDTH {
            let clipped = 7u8.saturating_sub(self.wx);
            let map = self.lcdc & lcdc::WINDOW_MAP != 0;
            for x in window_start..SCREEN_WIDTH {
                let map_x = (x - window_start) as u8 + clipped;
                (line.colors[x], line.attributes[x]) = self.map_pixel(map, map_x, self.window_line);
            }
            self.window_line += 1;
        }
    }

    /// Colour index and attributes of one pixel of a background map.
    fn map_pixel(&self, high_map: bool, x: u8, y: u8) -> (u8, u8) {
        let map = if high_map { 0x1c00 } else { 0x1800 };
        let cell = map + usize::from(y >> 3) * 32 + usize::from(x >> 3);
        let tile = self.vram[cell];
        let attributes = if self.cgb {
            self.vram[VRAM_BANK + cell]
        } else {
            0
        };
        let index = if self.lcdc & lcdc::TILE_DATA != 0 || tile >= 0x80 {
            usize::from(tile)
        } else {
            256 + usize::from(tile)
        };
        let flip = |position: u8, bit: u8| {
            if attributes & bit != 0 {
                7 - (position & 7)
            } else {
                position & 7
            }
        };
        let color = self.tile_pixel(
            usize::from(attributes & attribute::BANK != 0),
            index,
            flip(x, attribute::FLIP_X),
            flip(y, attribute::FLIP_Y),
        );
        (color, attributes)
    }

    /// Colour index (0-3) of one pixel of tile 0-383 in VRAM bank 0 or 1.
    pub fn tile_pixel(&self, bank: usize, tile: usize, x: u8, y: u8) -> u8 {
        let offset = bank * VRAM_BANK + tile * 16 + usize::from(y) * 2;
        let bit = 7 - x;
        (self.vram[offset] >> bit & 1) | (self.vram[offset + 1] >> bit & 1) << 1
    }

    fn render_sprites(&self, bg: &Line, pixels: &mut [u16; SCREEN_WIDTH]) {
        let (mut found, count) = self.sprites_on_line();
        let found = &mut found[..count];
        if !self.cgb {
            // Smaller X wins, then lower OAM position. CGB uses only the latter.
            found.sort_by_key(|&offset| (self.oam[usize::from(offset) + 1], offset));
        }
        // With LCDC bit 0 clear, CGB sprites cover the background regardless
        // of either priority bit.
        let sprites_on_top = self.cgb && self.lcdc & lcdc::BG_ENABLE == 0;
        let mut claimed = [false; SCREEN_WIDTH];
        for &offset in found.iter() {
            let offset = usize::from(offset);
            let [y, x, tile, attr] = self.oam[offset..offset + 4] else {
                unreachable!()
            };
            let mut row = self.line + 16 - y;
            let tile = if self.tall_sprites() {
                if attr & attribute::FLIP_Y != 0 {
                    row = 15 - row;
                }
                (tile & 0xfe) + (row >> 3)
            } else {
                if attr & attribute::FLIP_Y != 0 {
                    row = 7 - row;
                }
                tile
            };
            let bank = usize::from(self.cgb && attr & attribute::BANK != 0);
            for column in 0..8u8 {
                let screen_x = (usize::from(x) + usize::from(column)).wrapping_sub(8);
                if screen_x >= SCREEN_WIDTH || claimed[screen_x] {
                    continue;
                }
                let tile_x = if attr & attribute::FLIP_X != 0 {
                    7 - column
                } else {
                    column
                };
                let color = self.tile_pixel(bank, usize::from(tile), tile_x, row & 7);
                if color == 0 {
                    continue;
                }
                // The winning sprite hides lower-priority ones even when the
                // background then covers it.
                claimed[screen_x] = true;
                let behind = (attr | bg.attributes[screen_x]) & attribute::BEHIND_BG != 0;
                if bg.colors[screen_x] != 0 && behind && !sprites_on_top {
                    continue;
                }
                pixels[screen_x] = if self.cgb {
                    self.obj_palettes.color(attr, color)
                } else if attr & attribute::PALETTE != 0 {
                    u16::from(shade(self.obp1, color))
                } else {
                    u16::from(shade(self.obp0, color))
                };
            }
        }
    }

    pub(crate) fn sync(&mut self, io: &mut impl StateIo) {
        io.bytes(&mut self.vram[..]);
        self.bg_palettes.sync(io);
        self.obj_palettes.sync(io);
        io.bytes(&mut self.oam);
        for register in [
            &mut self.lcdc,
            &mut self.stat_select,
            &mut self.scy,
            &mut self.scx,
            &mut self.ly,
            &mut self.lyc,
            &mut self.bgp,
            &mut self.obp0,
            &mut self.obp1,
            &mut self.wy,
            &mut self.wx,
            &mut self.line,
            &mut self.window_line,
            &mut self.pending,
            &mut self.vram_bank,
        ] {
            io.u8(register);
        }
        for mode in [&mut self.mode, &mut self.visible_mode] {
            let mut code = *mode as u8;
            io.u8(&mut code);
            *mode = match code {
                0 => Mode::HBlank,
                1 => Mode::VBlank,
                2 => Mode::OamScan,
                _ => Mode::Drawing,
            };
        }
        io.u16(&mut self.dot);
        io.u16(&mut self.drawing_start);
        io.u16(&mut self.drawing_dots);
        io.bool(&mut self.window_triggered);
        io.bool(&mut self.stat_line);
        io.bool(&mut self.coincidence);
        io.bool(&mut self.hblank_started);
        io.picture(&mut self.back[..]);
        io.picture(&mut self.front[..]);
    }
}

/// Maps a colour index through a palette register to a shade.
pub fn shade(palette: u8, color: u8) -> u8 {
    palette >> (color * 2) & 3
}
