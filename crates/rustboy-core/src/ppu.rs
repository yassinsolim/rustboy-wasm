//! Scanline PPU. Mode timing is dot-accurate to one M-cycle; pixels of a line
//! are composed at once when mode 3 ends.

use crate::mmu::interrupt;
use crate::state::StateIo;

pub const SCREEN_WIDTH: usize = 160;
pub const SCREEN_HEIGHT: usize = 144;
const PIXELS: usize = SCREEN_WIDTH * SCREEN_HEIGHT;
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

/// Sprite attribute bits.
pub mod attribute {
    pub const PALETTE: u8 = 0x10;
    pub const FLIP_X: u8 = 0x20;
    pub const FLIP_Y: u8 = 0x40;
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

#[derive(Clone)]
pub struct Ppu {
    pub vram: Box<[u8; 0x2000]>,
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
    back: Box<[u8; PIXELS]>,
    front: Box<[u8; PIXELS]>,
    /// Set at every VBlank; the host clears it.
    pub frame_ready: bool,
}

impl Ppu {
    pub(crate) fn new() -> Self {
        Self {
            vram: Box::new([0; 0x2000]),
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
            back: Box::new([0; PIXELS]),
            front: Box::new([0; PIXELS]),
            frame_ready: false,
        }
    }

    pub fn framebuffer(&self) -> &[u8] {
        &self.front[..]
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
            self.front.fill(0);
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

    fn window_visible(&self) -> bool {
        self.lcdc & lcdc::WINDOW_ENABLE != 0
            && self.lcdc & lcdc::BG_ENABLE != 0
            && self.window_triggered
            && self.wx <= 166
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
        let mut colors = [0u8; SCREEN_WIDTH];
        if self.lcdc & lcdc::BG_ENABLE != 0 {
            self.render_background(&mut colors);
        }
        let mut shades = colors.map(|c| shade(self.bgp, c));
        if self.lcdc & lcdc::OBJ_ENABLE != 0 {
            self.render_sprites(&colors, &mut shades);
        }
        let start = usize::from(self.line) * SCREEN_WIDTH;
        self.back[start..start + SCREEN_WIDTH].copy_from_slice(&shades);
    }

    fn render_background(&mut self, colors: &mut [u8; SCREEN_WIDTH]) {
        let window_start = if self.window_visible() {
            usize::from(self.wx.saturating_sub(7))
        } else {
            SCREEN_WIDTH
        };
        let y = self.line.wrapping_add(self.scy);
        for (x, color) in colors[..window_start].iter_mut().enumerate() {
            let x = (x as u8).wrapping_add(self.scx);
            *color = self.map_pixel(self.lcdc & lcdc::BG_MAP != 0, x, y);
        }
        if window_start < SCREEN_WIDTH {
            let clipped = 7u8.saturating_sub(self.wx);
            for (x, color) in colors[window_start..].iter_mut().enumerate() {
                let map = self.lcdc & lcdc::WINDOW_MAP != 0;
                *color = self.map_pixel(map, x as u8 + clipped, self.window_line);
            }
            self.window_line += 1;
        }
    }

    fn map_pixel(&self, high_map: bool, x: u8, y: u8) -> u8 {
        let map = if high_map { 0x1c00 } else { 0x1800 };
        let tile = self.vram[map + usize::from(y >> 3) * 32 + usize::from(x >> 3)];
        let index = if self.lcdc & lcdc::TILE_DATA != 0 || tile >= 0x80 {
            usize::from(tile)
        } else {
            256 + usize::from(tile)
        };
        self.tile_pixel(index, x & 7, y & 7)
    }

    /// Colour index (0-3) of one pixel of tile 0-383.
    pub fn tile_pixel(&self, tile: usize, x: u8, y: u8) -> u8 {
        let offset = tile * 16 + usize::from(y) * 2;
        let bit = 7 - x;
        (self.vram[offset] >> bit & 1) | (self.vram[offset + 1] >> bit & 1) << 1
    }

    fn render_sprites(&self, bg: &[u8; SCREEN_WIDTH], shades: &mut [u8; SCREEN_WIDTH]) {
        let (mut found, count) = self.sprites_on_line();
        let found = &mut found[..count];
        // Smaller X wins, then lower OAM position.
        found.sort_by_key(|&offset| (self.oam[usize::from(offset) + 1], offset));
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
            let palette = if attr & attribute::PALETTE != 0 {
                self.obp1
            } else {
                self.obp0
            };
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
                let color = self.tile_pixel(usize::from(tile), tile_x, row & 7);
                if color == 0 {
                    continue;
                }
                // The winning sprite hides lower-priority ones even when the
                // background then covers it.
                claimed[screen_x] = true;
                if attr & attribute::BEHIND_BG == 0 || bg[screen_x] == 0 {
                    shades[screen_x] = shade(palette, color);
                }
            }
        }
    }

    pub(crate) fn sync(&mut self, io: &mut impl StateIo) {
        io.bytes(&mut self.vram[..]);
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
        io.bytes(&mut self.back[..]);
        io.bytes(&mut self.front[..]);
    }
}

/// Maps a colour index through a palette register to a shade.
pub fn shade(palette: u8, color: u8) -> u8 {
    palette >> (color * 2) & 3
}
