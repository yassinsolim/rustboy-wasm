//! Sharp SM83 CPU. Every bus access and internal delay ticks the machine, so
//! instruction timing falls out of the access pattern.

use crate::mmu::Bus;
use crate::state::StateIo;

pub const FLAG_Z: u8 = 0x80;
pub const FLAG_N: u8 = 0x40;
pub const FLAG_H: u8 = 0x20;
pub const FLAG_C: u8 = 0x10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cpu {
    pub a: u8,
    /// Low nibble is always zero.
    pub f: u8,
    pub b: u8,
    pub c: u8,
    pub d: u8,
    pub e: u8,
    pub h: u8,
    pub l: u8,
    pub sp: u16,
    pub pc: u16,
    pub ime: bool,
    /// EI takes effect after the instruction that follows it.
    ei_pending: bool,
    pub halted: bool,
    /// HALT with IME off and an interrupt pending: the next byte is read twice.
    halt_bug: bool,
    pub stopped: bool,
    /// An undefined opcode hangs the CPU until reset.
    pub locked: bool,
}

impl Cpu {
    /// Registers as left by the DMG boot ROM.
    pub fn post_boot() -> Self {
        Self {
            a: 0x01,
            f: 0xb0,
            b: 0x00,
            c: 0x13,
            d: 0x00,
            e: 0xd8,
            h: 0x01,
            l: 0x4d,
            sp: 0xfffe,
            pc: 0x0100,
            ime: false,
            ei_pending: false,
            halted: false,
            halt_bug: false,
            stopped: false,
            locked: false,
        }
    }

    pub fn af(&self) -> u16 {
        u16::from_be_bytes([self.a, self.f])
    }
    pub fn bc(&self) -> u16 {
        u16::from_be_bytes([self.b, self.c])
    }
    pub fn de(&self) -> u16 {
        u16::from_be_bytes([self.d, self.e])
    }
    pub fn hl(&self) -> u16 {
        u16::from_be_bytes([self.h, self.l])
    }
    pub fn set_af(&mut self, v: u16) {
        [self.a, self.f] = (v & 0xfff0).to_be_bytes();
    }
    pub fn set_bc(&mut self, v: u16) {
        [self.b, self.c] = v.to_be_bytes();
    }
    pub fn set_de(&mut self, v: u16) {
        [self.d, self.e] = v.to_be_bytes();
    }
    pub fn set_hl(&mut self, v: u16) {
        [self.h, self.l] = v.to_be_bytes();
    }

    /// Registers as left by the CGB boot ROM.
    pub fn post_boot_color() -> Self {
        Self {
            a: 0x11,
            f: FLAG_Z,
            b: 0x00,
            c: 0x00,
            d: 0xff,
            e: 0x56,
            h: 0x00,
            l: 0x0d,
            ..Self::post_boot()
        }
    }

    /// Runs one instruction or interrupt dispatch; returns T-cycles.
    pub(crate) fn step(&mut self, bus: &mut Bus) -> u32 {
        if self.stopped {
            // The oscillator is off: nothing ticks until a button is pressed.
            self.stopped = bus.joypad.buttons() == 0;
            return 4;
        }
        let start = bus.cycles();
        if !self.halted {
            bus.run_hblank_dma();
        }
        let pending = bus.pending_interrupts();
        if pending != 0 {
            self.halted = false;
        }
        if self.locked || self.halted {
            bus.tick();
        } else if self.ime && pending != 0 {
            self.dispatch_interrupt(bus);
        } else {
            if self.ei_pending {
                self.ei_pending = false;
                self.ime = true;
            }
            let opcode = self.fetch(bus);
            if self.halt_bug {
                self.halt_bug = false;
                self.pc = self.pc.wrapping_sub(1);
            }
            self.execute(bus, opcode);
        }
        (bus.cycles() - start) as u32
    }

    fn dispatch_interrupt(&mut self, bus: &mut Bus) {
        self.ime = false;
        bus.tick();
        bus.tick();
        let [hi, lo] = self.pc.to_be_bytes();
        self.push_byte(bus, hi);
        // The high byte may have landed on IE, which changes or cancels the
        // dispatch.
        let pending = bus.pending_interrupts();
        self.push_byte(bus, lo);
        self.pc = if pending == 0 {
            0
        } else {
            let index = pending.trailing_zeros() as u16;
            bus.acknowledge_interrupt(1 << index);
            0x40 + index * 8
        };
        bus.tick();
    }

    fn read(&mut self, bus: &mut Bus, addr: u16) -> u8 {
        bus.tick();
        bus.read(addr)
    }

    fn write(&mut self, bus: &mut Bus, addr: u16, value: u8) {
        bus.tick();
        bus.write(addr, value);
    }

    fn fetch(&mut self, bus: &mut Bus) -> u8 {
        let byte = self.read(bus, self.pc);
        self.pc = self.pc.wrapping_add(1);
        byte
    }

    fn fetch16(&mut self, bus: &mut Bus) -> u16 {
        let lo = self.fetch(bus);
        let hi = self.fetch(bus);
        u16::from_le_bytes([lo, hi])
    }

    fn push_byte(&mut self, bus: &mut Bus, value: u8) {
        self.sp = self.sp.wrapping_sub(1);
        self.write(bus, self.sp, value);
    }

    fn push(&mut self, bus: &mut Bus, value: u16) {
        bus.tick();
        let [hi, lo] = value.to_be_bytes();
        self.push_byte(bus, hi);
        self.push_byte(bus, lo);
    }

    fn pop(&mut self, bus: &mut Bus) -> u16 {
        let lo = self.read(bus, self.sp);
        let hi = self.read(bus, self.sp.wrapping_add(1));
        self.sp = self.sp.wrapping_add(2);
        u16::from_le_bytes([lo, hi])
    }

    /// Operand order of the encoding: B C D E H L [HL] A.
    fn get_r8(&mut self, bus: &mut Bus, index: u8) -> u8 {
        match index {
            0 => self.b,
            1 => self.c,
            2 => self.d,
            3 => self.e,
            4 => self.h,
            5 => self.l,
            6 => self.read(bus, self.hl()),
            _ => self.a,
        }
    }

    fn set_r8(&mut self, bus: &mut Bus, index: u8, value: u8) {
        match index {
            0 => self.b = value,
            1 => self.c = value,
            2 => self.d = value,
            3 => self.e = value,
            4 => self.h = value,
            5 => self.l = value,
            6 => self.write(bus, self.hl(), value),
            _ => self.a = value,
        }
    }

    fn get_r16(&self, index: u8) -> u16 {
        match index {
            0 => self.bc(),
            1 => self.de(),
            2 => self.hl(),
            _ => self.sp,
        }
    }

    fn set_r16(&mut self, index: u8, value: u16) {
        match index {
            0 => self.set_bc(value),
            1 => self.set_de(value),
            2 => self.set_hl(value),
            _ => self.sp = value,
        }
    }

    /// Address for `ld a, [rr]` forms: BC, DE, HL+, HL-.
    fn indirect_address(&mut self, index: u8) -> u16 {
        let hl = self.hl();
        match index {
            0 => self.bc(),
            1 => self.de(),
            2 => {
                self.set_hl(hl.wrapping_add(1));
                hl
            }
            _ => {
                self.set_hl(hl.wrapping_sub(1));
                hl
            }
        }
    }

    fn flag(&self, flag: u8) -> bool {
        self.f & flag != 0
    }

    fn set_flags(&mut self, z: bool, n: bool, h: bool, c: bool) {
        self.f = u8::from(z) << 7 | u8::from(n) << 6 | u8::from(h) << 5 | u8::from(c) << 4;
    }

    /// Condition order of the encoding: NZ Z NC C.
    fn condition(&self, index: u8) -> bool {
        let flag = if index < 2 { FLAG_Z } else { FLAG_C };
        self.flag(flag) == (index & 1 != 0)
    }

    fn execute(&mut self, bus: &mut Bus, op: u8) {
        let y = op >> 3 & 7;
        let z = op & 7;
        match op {
            0x00 => {}
            0x08 => {
                let addr = self.fetch16(bus);
                let [hi, lo] = self.sp.to_be_bytes();
                self.write(bus, addr, lo);
                self.write(bus, addr.wrapping_add(1), hi);
            }
            0x10 => {
                self.fetch(bus);
                bus.write(0xff04, 0);
                if !bus.switch_speed() {
                    self.stopped = bus.joypad.buttons() == 0;
                }
            }
            0x18 => self.jump_relative(bus, true),
            0x20 | 0x28 | 0x30 | 0x38 => {
                let taken = self.condition(y - 4);
                self.jump_relative(bus, taken);
            }
            0x01 | 0x11 | 0x21 | 0x31 => {
                let value = self.fetch16(bus);
                self.set_r16(y >> 1, value);
            }
            0x09 | 0x19 | 0x29 | 0x39 => {
                bus.tick();
                let (hl, rhs) = (self.hl(), self.get_r16(y >> 1));
                let (sum, carry) = hl.overflowing_add(rhs);
                let half = (hl & 0xfff) + (rhs & 0xfff) > 0xfff;
                self.set_flags(self.flag(FLAG_Z), false, half, carry);
                self.set_hl(sum);
            }
            0x02 | 0x12 | 0x22 | 0x32 => {
                let addr = self.indirect_address(y >> 1);
                self.write(bus, addr, self.a);
            }
            0x0a | 0x1a | 0x2a | 0x3a => {
                let addr = self.indirect_address(y >> 1);
                self.a = self.read(bus, addr);
            }
            0x03 | 0x13 | 0x23 | 0x33 => {
                bus.tick();
                self.set_r16(y >> 1, self.get_r16(y >> 1).wrapping_add(1));
            }
            0x0b | 0x1b | 0x2b | 0x3b => {
                bus.tick();
                self.set_r16(y >> 1, self.get_r16(y >> 1).wrapping_sub(1));
            }
            0x07 | 0x0f | 0x17 | 0x1f => {
                self.a = self.rotate(y, self.a);
                self.f &= FLAG_C;
            }
            0x27 => self.daa(),
            0x2f => {
                self.a = !self.a;
                self.f |= FLAG_N | FLAG_H;
            }
            0x37 => self.set_flags(self.flag(FLAG_Z), false, false, true),
            0x3f => self.set_flags(self.flag(FLAG_Z), false, false, !self.flag(FLAG_C)),
            0x01..=0x3f => match z {
                4 => {
                    let value = self.get_r8(bus, y).wrapping_add(1);
                    self.set_flags(value == 0, false, value & 0xf == 0, self.flag(FLAG_C));
                    self.set_r8(bus, y, value);
                }
                5 => {
                    let value = self.get_r8(bus, y).wrapping_sub(1);
                    self.set_flags(value == 0, true, value & 0xf == 0xf, self.flag(FLAG_C));
                    self.set_r8(bus, y, value);
                }
                _ => {
                    let value = self.fetch(bus);
                    self.set_r8(bus, y, value);
                }
            },
            0x76 => {
                if !self.ime && bus.pending_interrupts() != 0 {
                    self.halt_bug = true;
                } else {
                    self.halted = true;
                }
            }
            0x40..=0x7f => {
                let value = self.get_r8(bus, z);
                self.set_r8(bus, y, value);
            }
            0x80..=0xbf => {
                let value = self.get_r8(bus, z);
                self.alu(y, value);
            }
            0xc6 | 0xce | 0xd6 | 0xde | 0xe6 | 0xee | 0xf6 | 0xfe => {
                let value = self.fetch(bus);
                self.alu(y, value);
            }
            0xc0 | 0xc8 | 0xd0 | 0xd8 => {
                bus.tick();
                if self.condition(y) {
                    self.ret(bus);
                }
            }
            0xc9 => self.ret(bus),
            0xd9 => {
                self.ret(bus);
                self.ime = true;
            }
            0xc1 | 0xd1 | 0xe1 | 0xf1 => {
                let value = self.pop(bus);
                match y >> 1 {
                    3 => self.set_af(value),
                    pair => self.set_r16(pair, value),
                }
            }
            0xc5 | 0xd5 | 0xe5 | 0xf5 => {
                let value = match y >> 1 {
                    3 => self.af(),
                    pair => self.get_r16(pair),
                };
                self.push(bus, value);
            }
            0xc3 | 0xc2 | 0xca | 0xd2 | 0xda => {
                let target = self.fetch16(bus);
                if op == 0xc3 || self.condition(y) {
                    bus.tick();
                    self.pc = target;
                }
            }
            0xcd | 0xc4 | 0xcc | 0xd4 | 0xdc => {
                let target = self.fetch16(bus);
                if op == 0xcd || self.condition(y) {
                    self.push(bus, self.pc);
                    self.pc = target;
                }
            }
            0xc7 | 0xcf | 0xd7 | 0xdf | 0xe7 | 0xef | 0xf7 | 0xff => {
                self.push(bus, self.pc);
                self.pc = u16::from(op & 0x38);
            }
            0xcb => {
                let op = self.fetch(bus);
                self.execute_cb(bus, op);
            }
            0xe0 => {
                let addr = 0xff00 | u16::from(self.fetch(bus));
                self.write(bus, addr, self.a);
            }
            0xf0 => {
                let addr = 0xff00 | u16::from(self.fetch(bus));
                self.a = self.read(bus, addr);
            }
            0xe2 => self.write(bus, 0xff00 | u16::from(self.c), self.a),
            0xf2 => self.a = self.read(bus, 0xff00 | u16::from(self.c)),
            0xea => {
                let addr = self.fetch16(bus);
                self.write(bus, addr, self.a);
            }
            0xfa => {
                let addr = self.fetch16(bus);
                self.a = self.read(bus, addr);
            }
            0xe8 => {
                let sum = self.sp_plus_offset(bus);
                bus.tick();
                bus.tick();
                self.sp = sum;
            }
            0xf8 => {
                let sum = self.sp_plus_offset(bus);
                bus.tick();
                self.set_hl(sum);
            }
            0xf9 => {
                bus.tick();
                self.sp = self.hl();
            }
            0xe9 => self.pc = self.hl(),
            0xf3 => self.ime = false,
            0xfb => self.ei_pending = !self.ime,
            0xd3 | 0xdb | 0xdd | 0xe3 | 0xe4 | 0xeb | 0xec | 0xed | 0xf4 | 0xfc | 0xfd => {
                self.locked = true;
            }
        }
    }

    fn jump_relative(&mut self, bus: &mut Bus, taken: bool) {
        let offset = self.fetch(bus) as i8;
        if taken {
            bus.tick();
            self.pc = self.pc.wrapping_add_signed(i16::from(offset));
        }
    }

    fn ret(&mut self, bus: &mut Bus) {
        self.pc = self.pop(bus);
        bus.tick();
    }

    /// Flags come from unsigned addition of the low byte, whatever the sign.
    fn sp_plus_offset(&mut self, bus: &mut Bus) -> u16 {
        let raw = self.fetch(bus);
        let low = self.sp as u8;
        let half = (low & 0xf) + (raw & 0xf) > 0xf;
        let carry = low.checked_add(raw).is_none();
        self.set_flags(false, false, half, carry);
        self.sp.wrapping_add_signed(i16::from(raw as i8))
    }

    /// Operation order of the encoding: ADD ADC SUB SBC AND XOR OR CP.
    fn alu(&mut self, operation: u8, rhs: u8) {
        let a = self.a;
        let carry_in = u8::from(matches!(operation, 1 | 3) && self.flag(FLAG_C));
        match operation {
            0 | 1 => {
                let sum = u16::from(a) + u16::from(rhs) + u16::from(carry_in);
                self.a = sum as u8;
                let half = (a & 0xf) + (rhs & 0xf) + carry_in > 0xf;
                self.set_flags(self.a == 0, false, half, sum > 0xff);
            }
            2 | 3 | 7 => {
                let result = a.wrapping_sub(rhs).wrapping_sub(carry_in);
                let half = a & 0xf < (rhs & 0xf) + carry_in;
                let borrow = u16::from(a) < u16::from(rhs) + u16::from(carry_in);
                self.set_flags(result == 0, true, half, borrow);
                if operation != 7 {
                    self.a = result;
                }
            }
            4 => {
                self.a &= rhs;
                self.set_flags(self.a == 0, false, true, false);
            }
            5 => {
                self.a ^= rhs;
                self.set_flags(self.a == 0, false, false, false);
            }
            _ => {
                self.a |= rhs;
                self.set_flags(self.a == 0, false, false, false);
            }
        }
    }

    fn daa(&mut self) {
        let mut adjust = 0;
        let mut carry = self.flag(FLAG_C);
        let subtract = self.flag(FLAG_N);
        if self.flag(FLAG_H) || (!subtract && self.a & 0xf > 9) {
            adjust |= 0x06;
        }
        if carry || (!subtract && self.a > 0x99) {
            adjust |= 0x60;
            carry = true;
        }
        self.a = if subtract {
            self.a.wrapping_sub(adjust)
        } else {
            self.a.wrapping_add(adjust)
        };
        self.set_flags(self.a == 0, subtract, false, carry);
    }

    /// Operation order of the CB encoding: RLC RRC RL RR SLA SRA SWAP SRL.
    fn rotate(&mut self, operation: u8, v: u8) -> u8 {
        let carry_in = u8::from(self.flag(FLAG_C));
        let (result, carry) = match operation {
            0 => (v.rotate_left(1), v & 0x80),
            1 => (v.rotate_right(1), v & 1),
            2 => (v << 1 | carry_in, v & 0x80),
            3 => (v >> 1 | carry_in << 7, v & 1),
            4 => (v << 1, v & 0x80),
            5 => (v >> 1 | v & 0x80, v & 1),
            6 => (v.rotate_left(4), 0),
            _ => (v >> 1, v & 1),
        };
        self.set_flags(result == 0, false, false, carry != 0);
        result
    }

    fn execute_cb(&mut self, bus: &mut Bus, op: u8) {
        let y = op >> 3 & 7;
        let target = op & 7;
        let value = self.get_r8(bus, target);
        let result = match op >> 6 {
            0 => self.rotate(y, value),
            1 => {
                self.set_flags(value >> y & 1 == 0, false, true, self.flag(FLAG_C));
                return;
            }
            2 => value & !(1 << y),
            _ => value | 1 << y,
        };
        self.set_r8(bus, target, result);
    }

    pub(crate) fn sync(&mut self, io: &mut impl StateIo) {
        for register in [
            &mut self.a,
            &mut self.f,
            &mut self.b,
            &mut self.c,
            &mut self.d,
            &mut self.e,
            &mut self.h,
            &mut self.l,
        ] {
            io.u8(register);
        }
        io.u16(&mut self.sp);
        io.u16(&mut self.pc);
        io.bool(&mut self.ime);
        io.bool(&mut self.ei_pending);
        io.bool(&mut self.halted);
        io.bool(&mut self.halt_bug);
        io.bool(&mut self.stopped);
        io.bool(&mut self.locked);
    }
}
