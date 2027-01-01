//! The 2×4 button matrix behind P1 (0xFF00).

use crate::state::StateIo;

/// Bit positions in the button mask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Button {
    Right = 0x01,
    Left = 0x02,
    Up = 0x04,
    Down = 0x08,
    A = 0x10,
    B = 0x20,
    Select = 0x40,
    Start = 0x80,
}

#[derive(Clone)]
pub struct Joypad {
    buttons: u8,
    /// P1 bits 4-5: a 0 selects the d-pad or the action buttons.
    select: u8,
}

impl Joypad {
    pub(crate) fn new() -> Self {
        Self {
            buttons: 0,
            select: 0,
        }
    }

    pub fn buttons(&self) -> u8 {
        self.buttons
    }

    pub(crate) fn read(&self) -> u8 {
        0xc0 | self.select | self.lines()
    }

    /// Active-low state of the four input lines.
    fn lines(&self) -> u8 {
        let mut pressed = 0;
        if self.select & 0x10 == 0 {
            pressed |= self.buttons & 0x0f;
        }
        if self.select & 0x20 == 0 {
            pressed |= self.buttons >> 4;
        }
        !pressed & 0x0f
    }

    /// Returns true when a line falls, which requests the joypad interrupt.
    pub(crate) fn write(&mut self, value: u8) -> bool {
        let before = self.lines();
        self.select = value & 0x30;
        before & !self.lines() != 0
    }

    pub(crate) fn set_buttons(&mut self, mask: u8) -> bool {
        let before = self.lines();
        self.buttons = mask;
        before & !self.lines() != 0
    }

    pub(crate) fn sync(&mut self, io: &mut impl StateIo) {
        io.u8(&mut self.buttons);
        io.u8(&mut self.select);
    }
}
