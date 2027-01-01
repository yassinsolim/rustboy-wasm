mod common;

use common::{idle, machine};
use rustboy_core::{GameBoy, SAMPLE_RATE};

fn play(writes: &[(u16, u8)]) -> GameBoy {
    let mut gb = machine(&[]);
    gb.bus.write(0xff26, 0x00);
    gb.bus.write(0xff26, 0x80);
    gb.bus.write(0xff24, 0x77);
    gb.bus.write(0xff25, 0xff);
    for &(addr, value) in writes {
        gb.bus.write(addr, value);
    }
    gb
}

fn record(gb: &mut GameBoy, cycles: u32) -> Vec<f32> {
    gb.bus.apu.clear_samples();
    idle(gb, cycles);
    gb.bus.apu.samples().to_vec()
}

fn swing(samples: &[f32]) -> f32 {
    let (low, high) = samples
        .iter()
        .fold((0f32, 0f32), |(l, h), &s| (l.min(s), h.max(s)));
    high - low
}

#[test]
fn produces_44100_stereo_samples_per_second() {
    let mut gb = play(&[]);
    let samples = record(&mut gb, rustboy_core::CLOCK_HZ / 8);
    assert!(samples.len().abs_diff(SAMPLE_RATE as usize / 8 * 2) <= 2);
}

#[test]
fn each_channel_is_audible_on_its_own() {
    let channels: [(&str, &[(u16, u8)]); 4] = [
        (
            "pulse 1",
            &[
                (0xff11, 0x80),
                (0xff12, 0xf0),
                (0xff13, 0x00),
                (0xff14, 0x87),
            ],
        ),
        (
            "pulse 2",
            &[
                (0xff16, 0x80),
                (0xff17, 0xf0),
                (0xff18, 0x00),
                (0xff19, 0x87),
            ],
        ),
        (
            "wave",
            &[
                (0xff30, 0xff),
                (0xff1a, 0x80),
                (0xff1c, 0x20),
                (0xff1d, 0x00),
                (0xff1e, 0x87),
            ],
        ),
        ("noise", &[(0xff21, 0xf0), (0xff22, 0x33), (0xff23, 0x80)]),
    ];
    for (i, (name, writes)) in channels.into_iter().enumerate() {
        let mut gb = play(writes);
        assert_eq!(gb.bus.read(0xff26) & 0x0f, 1 << i, "{name} status");
        let samples = record(&mut gb, 100_000);
        assert!(swing(&samples) > 0.1, "{name} swings {}", swing(&samples));
        assert!(samples.iter().all(|s| s.abs() <= 1.0));
    }
}

#[test]
fn pulse_pitch_follows_the_frequency_register() {
    // 131072 / (2048 - 1750) = 439.8 Hz
    let mut gb = play(&[
        (0xff16, 0x80),
        (0xff17, 0xf0),
        (0xff18, 0xd6),
        (0xff19, 0x86),
    ]);
    record(&mut gb, 400_000); // let the high-pass filter settle
    let samples = record(&mut gb, rustboy_core::CLOCK_HZ / 8);
    let left: Vec<f32> = samples.iter().step_by(2).copied().collect();
    let rising = left
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count();
    assert!(rising.abs_diff(55) <= 1, "{} Hz", rising * 8);
}

#[test]
fn panning_silences_the_other_side() {
    let mut gb = play(&[(0xff25, 0x10), (0xff12, 0xf0), (0xff14, 0x87)]);
    let samples = record(&mut gb, 100_000);
    let side = |offset| {
        swing(
            &samples
                .iter()
                .skip(offset)
                .step_by(2)
                .copied()
                .collect::<Vec<_>>(),
        )
    };
    assert!(side(0) > 0.1);
    assert_eq!(side(1), 0.0);
}

#[test]
fn length_counter_stops_a_channel() {
    let mut gb = play(&[(0xff16, 0xbf), (0xff17, 0xf0), (0xff19, 0xc7)]);
    assert_eq!(gb.bus.read(0xff26) & 2, 2);
    idle(&mut gb, 2 * 16_384);
    assert_eq!(gb.bus.read(0xff26) & 2, 0);
}

#[test]
fn envelope_fades_to_silence() {
    let mut gb = play(&[
        (0xff16, 0xc0),
        (0xff17, 0x31),
        (0xff18, 0x00),
        (0xff19, 0x87),
    ]);
    let peak = |gb: &mut GameBoy| {
        (0..2_000).fold(0, |max, _| {
            idle(gb, 4);
            max.max(gb.bus.apu.channel_levels()[1])
        })
    };
    assert_eq!(peak(&mut gb), 3);
    idle(&mut gb, 4 * 65_536);
    assert_eq!(peak(&mut gb), 0);
}

#[test]
fn sweep_overflow_disables_pulse_1() {
    let mut gb = play(&[
        (0xff10, 0x11),
        (0xff12, 0xf0),
        (0xff13, 0xff),
        (0xff14, 0x87),
    ]);
    assert_eq!(gb.bus.read(0xff26) & 1, 0);
    gb.bus.write(0xff13, 0x00);
    gb.bus.write(0xff14, 0x84);
    assert_eq!(gb.bus.read(0xff26) & 1, 1);
    idle(&mut gb, 200_000);
    assert_eq!(gb.bus.read(0xff26) & 1, 0);
}

#[test]
fn turning_the_dac_off_disables_the_channel() {
    let mut gb = play(&[(0xff12, 0xf0), (0xff14, 0x80)]);
    gb.bus.write(0xff12, 0x07);
    assert_eq!(gb.bus.read(0xff26) & 1, 0);
}

#[test]
fn power_off_clears_registers_but_not_wave_ram() {
    let mut gb = play(&[(0xff12, 0xf3), (0xff30, 0x5a)]);
    gb.bus.write(0xff26, 0);
    assert_eq!(gb.bus.read(0xff12), 0x00);
    assert_eq!(gb.bus.read(0xff25), 0x00);
    gb.bus.write(0xff12, 0xf3);
    assert_eq!(gb.bus.read(0xff12), 0x00);
    assert_eq!(gb.bus.read(0xff30), 0x5a);
    assert_eq!(gb.bus.read(0xff26), 0x70);
}

#[test]
fn write_only_bits_read_as_ones() {
    let gb = play(&[(0xff11, 0x80), (0xff13, 0x12)]);
    assert_eq!(gb.bus.read(0xff11), 0xbf);
    assert_eq!(gb.bus.read(0xff13), 0xff);
    assert_eq!(gb.bus.read(0xff15), 0xff);
}

#[test]
fn sample_buffer_is_bounded_when_the_host_stops_reading() {
    let mut gb = play(&[]);
    let samples = record(&mut gb, rustboy_core::CLOCK_HZ / 2);
    assert_eq!(samples.len(), SAMPLE_RATE as usize / 4 * 2);
}
