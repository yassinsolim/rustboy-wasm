//! DIV/TIMA/TMA/TAC. TIMA counts falling edges of one bit of the 16-bit
//! divider, so writes to DIV and TAC can clock it, as on hardware.

use crate::state::StateIo;

/// Divider bit that clocks the APU frame sequencer (512 Hz). In double speed
/// the divider runs twice as fast, so the next bit takes over.
const APU_BIT: u16 = 1 << 12;
/// Divider bit that shifts the serial port (8192 Hz).
const SERIAL_BIT: u16 = 1 << 8;

#[derive(Clone)]
pub struct Timer {
    /// The CPU, this timer and the serial port run at twice the usual clock.
    pub double_speed: bool,
    div: u16,
    tima: u8,
    tma: u8,
    tac: u8,
    /// TIMA wrapped last M-cycle; the reload and interrupt happen in the next.
    overflowed: bool,
    /// TIMA is being loaded from TMA in this M-cycle.
    reloading: bool,
    apu_edge: bool,
    serial_edge: bool,
}

impl Timer {
    /// The divider has been counting since power-on, for as long as the boot
    /// ROM of the model takes.
    pub(crate) fn new(cgb: bool) -> Self {
        Self {
            double_speed: false,
            div: if cgb { 0x1ea0 } else { 0xabc8 },
            tima: 0,
            tma: 0,
            tac: 0,
            overflowed: false,
            reloading: false,
            apu_edge: false,
            serial_edge: false,
        }
    }

    /// Advances one M-cycle. Returns true when the timer interrupt fires.
    pub(crate) fn tick(&mut self) -> bool {
        self.reloading = self.overflowed;
        if self.overflowed {
            self.overflowed = false;
            self.tima = self.tma;
        }
        self.update(self.div.wrapping_add(4), self.tac);
        self.reloading
    }

    /// Whether the frame sequencer was clocked since the last call.
    pub(crate) fn take_apu_edge(&mut self) -> bool {
        std::mem::take(&mut self.apu_edge)
    }

    /// Whether the serial clock fell since the last call.
    pub(crate) fn take_serial_edge(&mut self) -> bool {
        std::mem::take(&mut self.serial_edge)
    }

    pub(crate) fn read(&self, addr: u16) -> u8 {
        match addr {
            0xff04 => (self.div >> 8) as u8,
            0xff05 => self.tima,
            0xff06 => self.tma,
            _ => self.tac | 0xf8,
        }
    }

    /// Returns true when the write itself raises the timer interrupt.
    pub(crate) fn write(&mut self, addr: u16, value: u8) -> bool {
        match addr {
            0xff04 => self.update(0, self.tac),
            0xff05 => {
                // A write during the overflow cycle cancels the reload; one
                // during the reload cycle loses to TMA.
                if !self.reloading {
                    self.tima = value;
                    self.overflowed = false;
                }
            }
            0xff06 => {
                self.tma = value;
                if self.reloading {
                    self.tima = value;
                }
            }
            _ => {
                // An overflow caused by reconfiguring the timer skips the
                // usual one-cycle delay.
                let pending = self.overflowed;
                self.update(self.div, value & 7);
                if self.overflowed && !pending {
                    self.overflowed = false;
                    self.tima = self.tma;
                    return true;
                }
                self.overflowed = pending;
            }
        }
        false
    }

    fn update(&mut self, div: u16, tac: u8) {
        let before = signal(self.div, self.tac);
        let falling = self.div & !div;
        let apu_bit = if self.double_speed {
            APU_BIT << 1
        } else {
            APU_BIT
        };
        self.apu_edge |= falling & apu_bit != 0;
        self.serial_edge |= falling & SERIAL_BIT != 0;
        self.div = div;
        self.tac = tac;
        if before && !signal(div, tac) {
            let (next, wrapped) = self.tima.overflowing_add(1);
            self.tima = next;
            self.overflowed = wrapped;
        }
    }

    pub(crate) fn sync(&mut self, io: &mut impl StateIo) {
        io.bool(&mut self.double_speed);
        io.u16(&mut self.div);
        io.u8(&mut self.tima);
        io.u8(&mut self.tma);
        io.u8(&mut self.tac);
        io.bool(&mut self.overflowed);
        io.bool(&mut self.reloading);
        io.bool(&mut self.apu_edge);
        io.bool(&mut self.serial_edge);
    }
}

fn signal(div: u16, tac: u8) -> bool {
    let bit = [9, 3, 5, 7][usize::from(tac & 3)];
    tac & 4 != 0 && div >> bit & 1 != 0
}
