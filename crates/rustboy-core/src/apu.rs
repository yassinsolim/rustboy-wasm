//! Four-channel APU mixed down to stereo `f32` samples at [`SAMPLE_RATE`].

use crate::CLOCK_HZ;
use crate::state::StateIo;

pub const SAMPLE_RATE: u32 = 44_100;
/// Most stereo frames kept when the host does not drain the buffer.
const MAX_BUFFERED: usize = SAMPLE_RATE as usize / 4;
/// Output capacitor: 0.999958 per T-cycle, raised to the cycles per sample.
const HIGH_PASS: f32 = 0.996_013;

const DUTY: [u8; 4] = [0b0000_0001, 0b1000_0001, 0b1000_0111, 0b0111_1110];
/// Bits that always read as 1, for NR10..=NR51.
const READ_MASK: [u8; 0x16] = [
    0x80, 0x3f, 0x00, 0xff, 0xbf, // NR1x
    0xff, 0x3f, 0x00, 0xff, 0xbf, // NR2x
    0x7f, 0xff, 0x9f, 0xff, 0xbf, // NR3x
    0xff, 0xff, 0x00, 0x00, 0xbf, // NR4x
    0x00, 0x00, // NR50, NR51
];

#[derive(Clone, Default)]
struct Length {
    left: u16,
    enabled: bool,
}

impl Length {
    /// Returns true when the channel must stop.
    fn clock(&mut self) -> bool {
        if self.enabled && self.left > 0 {
            self.left -= 1;
            return self.left == 0;
        }
        false
    }

    /// NRx4 write. `skipped` means the next sequencer step does not clock
    /// lengths, which gives newly enabled counters one extra clock.
    fn control(&mut self, value: u8, max: u16, skipped: bool) -> bool {
        let was_enabled = self.enabled;
        self.enabled = value & 0x40 != 0;
        let mut expired = false;
        if skipped && !was_enabled {
            expired = self.clock();
        }
        if value & 0x80 != 0 && self.left == 0 {
            self.left = max;
            if skipped && self.enabled {
                self.left -= 1;
            }
        }
        expired
    }

    fn sync(&mut self, io: &mut impl StateIo) {
        io.u16(&mut self.left);
        io.bool(&mut self.enabled);
    }
}

#[derive(Clone, Default)]
struct Envelope {
    register: u8,
    volume: u8,
    timer: u8,
}

impl Envelope {
    fn dac_on(&self) -> bool {
        self.register & 0xf8 != 0
    }

    fn period(&self) -> u8 {
        self.register & 7
    }

    fn trigger(&mut self) {
        self.volume = self.register >> 4;
        self.timer = self.period();
    }

    fn clock(&mut self) {
        if self.period() == 0 {
            return;
        }
        self.timer = self.timer.saturating_sub(1);
        if self.timer == 0 {
            self.timer = self.period();
            if self.register & 8 != 0 {
                self.volume = (self.volume + 1).min(15);
            } else {
                self.volume = self.volume.saturating_sub(1);
            }
        }
    }

    fn sync(&mut self, io: &mut impl StateIo) {
        io.u8(&mut self.register);
        io.u8(&mut self.volume);
        io.u8(&mut self.timer);
    }
}

#[derive(Clone, Default)]
struct Sweep {
    register: u8,
    shadow: u16,
    timer: u8,
    enabled: bool,
    /// A subtraction was computed since the last trigger.
    negated: bool,
}

impl Sweep {
    fn period(&self) -> u8 {
        self.register >> 4 & 7
    }

    fn shift(&self) -> u8 {
        self.register & 7
    }

    fn reload_timer(&mut self) {
        self.timer = if self.period() == 0 { 8 } else { self.period() };
    }

    /// Next frequency, or `None` on overflow, which silences the channel.
    fn next(&mut self) -> Option<u16> {
        let delta = self.shadow >> self.shift();
        if self.register & 8 != 0 {
            self.negated = true;
            Some(self.shadow - delta)
        } else {
            Some(self.shadow + delta).filter(|&f| f < 2048)
        }
    }

    fn sync(&mut self, io: &mut impl StateIo) {
        io.u8(&mut self.register);
        io.u16(&mut self.shadow);
        io.u8(&mut self.timer);
        io.bool(&mut self.enabled);
        io.bool(&mut self.negated);
    }
}

#[derive(Clone, Default)]
struct Pulse {
    enabled: bool,
    duty: u8,
    position: u8,
    frequency: u16,
    timer: u16,
    length: Length,
    envelope: Envelope,
}

impl Pulse {
    fn tick(&mut self) {
        self.timer = self.timer.saturating_sub(1);
        if self.timer == 0 {
            self.timer = 2048 - self.frequency;
            self.position = (self.position + 1) & 7;
        }
    }

    fn output(&self) -> u8 {
        if self.enabled && DUTY[usize::from(self.duty)] >> self.position & 1 != 0 {
            self.envelope.volume
        } else {
            0
        }
    }

    fn write_envelope(&mut self, value: u8) {
        self.envelope.register = value;
        self.enabled &= self.envelope.dac_on();
    }

    /// NRx4. Returns true when the channel was triggered.
    fn write_control(&mut self, value: u8, skipped: bool) -> bool {
        self.frequency = self.frequency & 0xff | u16::from(value & 7) << 8;
        if self.length.control(value, 64, skipped) {
            self.enabled = false;
        }
        let triggered = value & 0x80 != 0;
        if triggered {
            self.enabled = self.envelope.dac_on();
            self.timer = 2048 - self.frequency;
            self.envelope.trigger();
        }
        triggered
    }

    fn sync(&mut self, io: &mut impl StateIo) {
        io.bool(&mut self.enabled);
        io.u8(&mut self.duty);
        io.u8(&mut self.position);
        io.u16(&mut self.frequency);
        io.u16(&mut self.timer);
        self.length.sync(io);
        self.envelope.sync(io);
    }
}

/// 2 MHz steps between a trigger and the start of the first wave period.
const WAVE_TRIGGER_DELAY: u16 = 3;

#[derive(Clone, Default)]
struct Wave {
    enabled: bool,
    dac_on: bool,
    volume: u8,
    position: u8,
    frequency: u16,
    timer: u16,
    length: Length,
    ram: [u8; 16],
    /// The byte being played. A trigger does not refill it, so the first
    /// sample still comes from the previous sound.
    buffer: u8,
    /// The channel read wave RAM in the last step of this M-cycle.
    just_read: bool,
}

impl Wave {
    fn tick(&mut self) {
        // Twice the pulse clock: two steps per M-cycle.
        for _ in 0..2 {
            self.just_read = false;
            if !self.enabled {
                continue;
            }
            self.timer = self.timer.saturating_sub(1);
            if self.timer == 0 {
                self.timer = 2048 - self.frequency;
                self.position = (self.position + 1) & 31;
                self.buffer = self.ram[usize::from(self.position >> 1)];
                self.just_read = true;
            }
        }
    }

    fn output(&self) -> u8 {
        if !self.enabled || self.volume == 0 {
            return 0;
        }
        let sample = if self.position & 1 == 0 {
            self.buffer >> 4
        } else {
            self.buffer & 0xf
        };
        sample >> (self.volume - 1)
    }

    /// The byte a CPU access to wave RAM reaches. While the channel plays, its
    /// own address is on the bus; DMG hardware answers only at the moment the
    /// channel reads.
    fn ram_index(&self, addr: u16, cgb: bool) -> Option<usize> {
        if !self.enabled {
            Some(usize::from(addr & 0xf))
        } else if cgb || self.just_read {
            Some(usize::from(self.position >> 1))
        } else {
            None
        }
    }

    fn trigger(&mut self, cgb: bool) {
        // On DMG, restarting just as the channel reads corrupts the start of
        // wave RAM with the bytes around the one being read.
        if !cgb && self.enabled && self.timer == 1 {
            let index = usize::from(((self.position + 1) & 31) >> 1);
            if index < 4 {
                self.ram[0] = self.ram[index];
            } else {
                let block = index & !3;
                self.ram.copy_within(block..block + 4, 0);
            }
        }
        self.enabled = self.dac_on;
        self.position = 0;
        self.timer = 2048 - self.frequency + WAVE_TRIGGER_DELAY;
    }

    fn sync(&mut self, io: &mut impl StateIo) {
        io.bool(&mut self.enabled);
        io.bool(&mut self.dac_on);
        io.u8(&mut self.volume);
        io.u8(&mut self.position);
        io.u16(&mut self.frequency);
        io.u16(&mut self.timer);
        self.length.sync(io);
        io.bytes(&mut self.ram);
        io.u8(&mut self.buffer);
        io.bool(&mut self.just_read);
    }
}

#[derive(Clone, Default)]
struct Noise {
    enabled: bool,
    polynomial: u8,
    lfsr: u16,
    timer: u32,
    length: Length,
    envelope: Envelope,
}

impl Noise {
    /// Period in M-cycles.
    fn period(&self) -> u32 {
        let divisor = match self.polynomial & 7 {
            0 => 2,
            code => u32::from(code) * 4,
        };
        divisor << (self.polynomial >> 4)
    }

    fn tick(&mut self) {
        self.timer = self.timer.saturating_sub(1);
        if self.timer > 0 {
            return;
        }
        self.timer = self.period();
        if self.polynomial >> 4 >= 14 {
            return;
        }
        let bit = (self.lfsr ^ self.lfsr >> 1) & 1;
        self.lfsr = self.lfsr >> 1 | bit << 14;
        if self.polynomial & 8 != 0 {
            self.lfsr = self.lfsr & !0x40 | bit << 6;
        }
    }

    fn output(&self) -> u8 {
        if self.enabled && self.lfsr & 1 == 0 {
            self.envelope.volume
        } else {
            0
        }
    }

    fn sync(&mut self, io: &mut impl StateIo) {
        io.bool(&mut self.enabled);
        io.u8(&mut self.polynomial);
        io.u16(&mut self.lfsr);
        io.u32(&mut self.timer);
        self.length.sync(io);
        self.envelope.sync(io);
    }
}

#[derive(Clone)]
pub struct Apu {
    cgb: bool,
    powered: bool,
    /// Last written values of NR10..=NR51.
    registers: [u8; 0x16],
    pulse1: Pulse,
    sweep: Sweep,
    pulse2: Pulse,
    wave: Wave,
    noise: Noise,
    /// Next frame sequencer step, 0-7.
    sequencer: u8,
    // Host-side resampling state; not part of save states.
    sum: [f32; 2],
    summed: f32,
    phase: u32,
    capacitor: [f32; 2],
    samples: Vec<f32>,
}

impl Apu {
    pub(crate) fn new(cgb: bool) -> Self {
        let mut apu = Self {
            cgb,
            powered: true,
            registers: [0; 0x16],
            pulse1: Pulse::default(),
            sweep: Sweep::default(),
            pulse2: Pulse::default(),
            wave: Wave::default(),
            noise: Noise::default(),
            sequencer: 0,
            sum: [0.0; 2],
            summed: 0.0,
            phase: 0,
            capacitor: [0.0; 2],
            samples: Vec::with_capacity(4096),
        };
        for (addr, value) in [
            (0xff10, 0x80),
            (0xff11, 0xbf),
            (0xff12, 0xf3),
            (0xff14, 0xbf),
            (0xff24, 0x77),
            (0xff25, 0xf3),
        ] {
            apu.write(addr, value);
        }
        // The boot chime has faded out, but its channel still reads as on.
        apu.pulse1.envelope.volume = 0;
        apu
    }

    /// Interleaved left/right samples in -1..=1 produced since the last clear.
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    pub fn clear_samples(&mut self) {
        self.samples.clear();
    }

    /// Volume (0-15) each channel plays at now, 0 when it is off. Unlike the
    /// output it does not swing with the waveform, so it suits level meters.
    pub fn channel_volumes(&self) -> [u8; 4] {
        let pulse = |p: &Pulse| if p.enabled { p.envelope.volume } else { 0 };
        let wave = match self.wave.volume {
            0 => 0,
            shift => 15 >> (shift - 1),
        };
        [
            pulse(&self.pulse1),
            pulse(&self.pulse2),
            if self.wave.enabled { wave } else { 0 },
            if self.noise.enabled {
                self.noise.envelope.volume
            } else {
                0
            },
        ]
    }

    /// Current digital output (0-15) of each channel.
    pub fn channel_levels(&self) -> [u8; 4] {
        [
            self.pulse1.output(),
            self.pulse2.output(),
            self.wave.output(),
            self.noise.output(),
        ]
    }

    fn channels_on(&self) -> u8 {
        u8::from(self.pulse1.enabled)
            | u8::from(self.pulse2.enabled) << 1
            | u8::from(self.wave.enabled) << 2
            | u8::from(self.noise.enabled) << 3
    }

    /// Advances one M-cycle.
    pub(crate) fn tick(&mut self) {
        self.pulse1.tick();
        self.pulse2.tick();
        self.wave.tick();
        self.noise.tick();
        self.mix();
    }

    fn mix(&mut self) {
        let dacs = [
            self.pulse1.envelope.dac_on(),
            self.pulse2.envelope.dac_on(),
            self.wave.dac_on,
            self.noise.envelope.dac_on(),
        ];
        let levels = self.channel_levels();
        let panning = self.registers[0x15];
        let mut mixed = [0.0f32; 2];
        for channel in 0..4 {
            if dacs[channel] {
                let analog = 1.0 - f32::from(levels[channel]) / 7.5;
                if panning >> channel & 0x10 != 0 {
                    mixed[0] += analog;
                }
                if panning >> channel & 1 != 0 {
                    mixed[1] += analog;
                }
            }
        }
        self.sum[0] += mixed[0];
        self.sum[1] += mixed[1];
        self.summed += 1.0;
        self.phase += 4 * SAMPLE_RATE;
        if self.phase >= CLOCK_HZ {
            self.phase -= CLOCK_HZ;
            self.emit_sample();
        }
    }

    /// Averages the M-cycles since the last sample, which keeps aliasing low.
    fn emit_sample(&mut self) {
        let master = self.registers[0x14];
        let volume = [master >> 4 & 7, master & 7];
        let full = self.samples.len() >= MAX_BUFFERED * 2;
        for (side, volume) in volume.into_iter().enumerate() {
            let input = self.sum[side] / self.summed * f32::from(volume + 1) / 32.0;
            let output = input - self.capacitor[side];
            self.capacitor[side] = input - output * HIGH_PASS;
            if !full {
                self.samples.push(output.clamp(-1.0, 1.0));
            }
        }
        self.sum = [0.0; 2];
        self.summed = 0.0;
    }

    /// 512 Hz step derived from the divider.
    pub(crate) fn clock_sequencer(&mut self) {
        if !self.powered {
            return;
        }
        if self.sequencer & 1 == 0 {
            self.pulse1.enabled &= !self.pulse1.length.clock();
            self.pulse2.enabled &= !self.pulse2.length.clock();
            self.wave.enabled &= !self.wave.length.clock();
            self.noise.enabled &= !self.noise.length.clock();
        }
        if self.sequencer & 3 == 2 {
            self.clock_sweep();
        }
        if self.sequencer == 7 {
            self.pulse1.envelope.clock();
            self.pulse2.envelope.clock();
            self.noise.envelope.clock();
        }
        self.sequencer = (self.sequencer + 1) & 7;
    }

    fn clock_sweep(&mut self) {
        self.sweep.timer = self.sweep.timer.saturating_sub(1);
        if self.sweep.timer > 0 {
            return;
        }
        self.sweep.reload_timer();
        if !self.sweep.enabled || self.sweep.period() == 0 {
            return;
        }
        match self.sweep.next() {
            Some(frequency) if self.sweep.shift() > 0 => {
                self.sweep.shadow = frequency;
                self.pulse1.frequency = frequency;
                if self.sweep.next().is_none() {
                    self.pulse1.enabled = false;
                }
            }
            Some(_) => {}
            None => self.pulse1.enabled = false,
        }
    }

    fn trigger_sweep(&mut self) {
        self.sweep.shadow = self.pulse1.frequency;
        self.sweep.reload_timer();
        self.sweep.enabled = self.sweep.register & 0x77 != 0;
        self.sweep.negated = false;
        if self.sweep.shift() > 0 && self.sweep.next().is_none() {
            self.pulse1.enabled = false;
        }
    }

    pub(crate) fn read(&self, addr: u16) -> u8 {
        match addr {
            0xff10..=0xff25 => {
                let index = usize::from(addr - 0xff10);
                self.registers[index] | READ_MASK[index]
            }
            0xff26 => u8::from(self.powered) << 7 | 0x70 | self.channels_on(),
            0xff30..=0xff3f => self
                .wave
                .ram_index(addr, self.cgb)
                .map_or(0xff, |index| self.wave.ram[index]),
            _ => 0xff,
        }
    }

    pub(crate) fn write(&mut self, addr: u16, value: u8) {
        match addr {
            0xff26 => self.set_power(value & 0x80 != 0),
            0xff30..=0xff3f => {
                if let Some(index) = self.wave.ram_index(addr, self.cgb) {
                    self.wave.ram[index] = value;
                }
            }
            0xff10..=0xff25 => {
                if self.powered {
                    self.registers[usize::from(addr - 0xff10)] = value;
                    self.write_channel(addr, value);
                } else if !self.cgb {
                    // On DMG the length counters stay writable.
                    match addr {
                        0xff11 => self.pulse1.length.left = 64 - u16::from(value & 0x3f),
                        0xff16 => self.pulse2.length.left = 64 - u16::from(value & 0x3f),
                        0xff1b => self.wave.length.left = 256 - u16::from(value),
                        0xff20 => self.noise.length.left = 64 - u16::from(value & 0x3f),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    fn write_channel(&mut self, addr: u16, value: u8) {
        let skipped = self.sequencer & 1 != 0;
        match addr {
            0xff10 => {
                self.sweep.register = value;
                // Leaving subtract mode after using it kills the channel.
                if self.sweep.negated && value & 8 == 0 {
                    self.pulse1.enabled = false;
                }
            }
            0xff11 | 0xff16 => {
                let pulse = self.pulse_at(addr);
                pulse.duty = value >> 6;
                pulse.length.left = 64 - u16::from(value & 0x3f);
            }
            0xff12 | 0xff17 => self.pulse_at(addr).write_envelope(value),
            0xff13 | 0xff18 => {
                let pulse = self.pulse_at(addr);
                pulse.frequency = pulse.frequency & 0x700 | u16::from(value);
            }
            0xff14 => {
                if self.pulse1.write_control(value, skipped) {
                    self.trigger_sweep();
                }
            }
            0xff19 => {
                self.pulse2.write_control(value, skipped);
            }
            0xff1a => {
                self.wave.dac_on = value & 0x80 != 0;
                self.wave.enabled &= self.wave.dac_on;
            }
            0xff1b => self.wave.length.left = 256 - u16::from(value),
            0xff1c => self.wave.volume = value >> 5 & 3,
            0xff1d => self.wave.frequency = self.wave.frequency & 0x700 | u16::from(value),
            0xff1e => {
                let wave = &mut self.wave;
                wave.frequency = wave.frequency & 0xff | u16::from(value & 7) << 8;
                if wave.length.control(value, 256, skipped) {
                    wave.enabled = false;
                }
                if value & 0x80 != 0 {
                    self.wave.trigger(self.cgb);
                }
            }
            0xff20 => self.noise.length.left = 64 - u16::from(value & 0x3f),
            0xff21 => {
                self.noise.envelope.register = value;
                self.noise.enabled &= self.noise.envelope.dac_on();
            }
            0xff22 => self.noise.polynomial = value,
            0xff23 => {
                let noise = &mut self.noise;
                if noise.length.control(value, 64, skipped) {
                    noise.enabled = false;
                }
                if value & 0x80 != 0 {
                    noise.enabled = noise.envelope.dac_on();
                    noise.lfsr = 0x7fff;
                    noise.timer = noise.period();
                    noise.envelope.trigger();
                }
            }
            _ => {}
        }
    }

    fn pulse_at(&mut self, addr: u16) -> &mut Pulse {
        if addr < 0xff15 {
            &mut self.pulse1
        } else {
            &mut self.pulse2
        }
    }

    fn set_power(&mut self, on: bool) {
        if self.powered && !on {
            let lengths = [
                self.pulse1.length.left,
                self.pulse2.length.left,
                self.wave.length.left,
                self.noise.length.left,
            ];
            let ram = self.wave.ram;
            self.registers = [0; 0x16];
            self.pulse1 = Pulse::default();
            self.pulse2 = Pulse::default();
            self.sweep = Sweep::default();
            self.wave = Wave::default();
            self.noise = Noise::default();
            self.wave.ram = ram;
            // Only DMG length counters survive.
            if !self.cgb {
                self.pulse1.length.left = lengths[0];
                self.pulse2.length.left = lengths[1];
                self.wave.length.left = lengths[2];
                self.noise.length.left = lengths[3];
            }
        } else if !self.powered && on {
            self.sequencer = 0;
        }
        self.powered = on;
    }

    pub(crate) fn sync(&mut self, io: &mut impl StateIo) {
        io.bool(&mut self.powered);
        io.bytes(&mut self.registers);
        self.pulse1.sync(io);
        self.sweep.sync(io);
        self.pulse2.sync(io);
        self.wave.sync(io);
        self.noise.sync(io);
        io.u8(&mut self.sequencer);
    }
}
