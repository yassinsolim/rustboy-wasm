mod common;

use common::{machine, run};
use rustboy_core::GameBoy;
use rustboy_core::cpu::{FLAG_C as C, FLAG_H as H, FLAG_N as N, FLAG_Z as Z};

/// Runs one instruction with A, B and F set; returns A and F.
fn alu(code: &[u8], a: u8, b: u8, f: u8) -> (u8, u8) {
    let mut gb = machine(code);
    (gb.cpu.a, gb.cpu.b, gb.cpu.f) = (a, b, f);
    gb.step();
    (gb.cpu.a, gb.cpu.f)
}

#[test]
fn post_boot_registers_match_the_dmg() {
    let cpu = common::cartridge(0, 0, 2).cpu;
    assert_eq!(
        [cpu.af(), cpu.bc(), cpu.de(), cpu.hl(), cpu.sp, cpu.pc],
        [0x01b0, 0x0013, 0x00d8, 0x014d, 0xfffe, 0x0100]
    );
    assert!(!cpu.ime);
}

/// T-cycles of every opcode with branches not taken; 0 marks undefined ones
/// and the ones with their own tests (STOP, HALT, CB).
#[rustfmt::skip]
const CYCLES: [u8; 256] = [
     4,12, 8, 8, 4, 4, 8, 4,20, 8, 8, 8, 4, 4, 8, 4,
     0,12, 8, 8, 4, 4, 8, 4,12, 8, 8, 8, 4, 4, 8, 4,
     8,12, 8, 8, 4, 4, 8, 4, 8, 8, 8, 8, 4, 4, 8, 4,
     8,12, 8, 8,12,12,12, 4, 8, 8, 8, 8, 4, 4, 8, 4,
     4, 4, 4, 4, 4, 4, 8, 4, 4, 4, 4, 4, 4, 4, 8, 4,
     4, 4, 4, 4, 4, 4, 8, 4, 4, 4, 4, 4, 4, 4, 8, 4,
     4, 4, 4, 4, 4, 4, 8, 4, 4, 4, 4, 4, 4, 4, 8, 4,
     8, 8, 8, 8, 8, 8, 0, 8, 4, 4, 4, 4, 4, 4, 8, 4,
     4, 4, 4, 4, 4, 4, 8, 4, 4, 4, 4, 4, 4, 4, 8, 4,
     4, 4, 4, 4, 4, 4, 8, 4, 4, 4, 4, 4, 4, 4, 8, 4,
     4, 4, 4, 4, 4, 4, 8, 4, 4, 4, 4, 4, 4, 4, 8, 4,
     4, 4, 4, 4, 4, 4, 8, 4, 4, 4, 4, 4, 4, 4, 8, 4,
     8,12,12,16,12,16, 8,16, 8,16,12, 0,12,24, 8,16,
     8,12,12, 0,12,16, 8,16, 8,16,12, 0,12, 0, 8,16,
    12,12, 8, 0, 0,16, 8,16,16, 4,16, 0, 0, 0, 8,16,
    12,12, 8, 4, 0,16, 8,16,12, 8,16, 4, 0, 0, 8,16,
];

#[test]
fn opcode_cycle_counts() {
    for (op, &expected) in CYCLES.iter().enumerate() {
        if expected == 0 {
            continue;
        }
        let op = op as u8;
        let mut gb = machine(&[op, 0x00, 0xc1]);
        gb.cpu.set_hl(0xc200);
        // NZ/NC branches sit in columns 0-7, Z/C branches in 8-F.
        gb.cpu.f = if op & 8 == 0 { Z | C } else { 0 };
        assert_eq!(gb.step(), u32::from(expected), "opcode {op:02x}");
    }
}

#[test]
fn taken_branches_cost_extra_cycles() {
    for (op, cycles) in [(0x20, 12), (0xc2, 16), (0xc4, 24), (0xc0, 20)] {
        let mut gb = machine(&[op, 0x10, 0xc1]);
        gb.cpu.sp = 0xdff0;
        gb.cpu.f = 0;
        assert_eq!(gb.step(), cycles, "opcode {op:02x}");
        assert_ne!(gb.cpu.pc, 0xc000 + 3);
    }
}

#[test]
fn prefixed_opcode_cycle_counts() {
    for op in 0..=255u8 {
        let mut gb = machine(&[0xcb, op]);
        gb.cpu.set_hl(0xc200);
        let expected = match (op & 7, op >> 6) {
            (6, 1) => 12,
            (6, _) => 16,
            _ => 8,
        };
        assert_eq!(gb.step(), expected, "opcode cb {op:02x}");
        assert_eq!(gb.cpu.pc, 0xc002);
    }
}

#[test]
fn add_sets_half_carry_and_carry() {
    assert_eq!(alu(&[0x80], 0x0f, 0x01, N), (0x10, H));
    assert_eq!(alu(&[0x80], 0xf0, 0x10, 0), (0x00, Z | C));
    assert_eq!(alu(&[0x80], 0xff, 0x01, 0), (0x00, Z | H | C));
    assert_eq!(alu(&[0x80], 0x12, 0x34, C), (0x46, 0));
}

#[test]
fn adc_includes_carry_in_both_carries() {
    assert_eq!(alu(&[0x88], 0x0f, 0x00, C), (0x10, H));
    assert_eq!(alu(&[0x88], 0xff, 0xff, C), (0xff, H | C));
    assert_eq!(alu(&[0x88], 0xfe, 0x01, C), (0x00, Z | H | C));
}

#[test]
fn sub_and_cp_share_flags_but_cp_keeps_a() {
    for (a, b, result, flags) in [
        (0x10, 0x01, 0x0f, N | H),
        (0x10, 0x20, 0xf0, N | C),
        (0x42, 0x42, 0x00, N | Z),
        (0x00, 0x01, 0xff, N | H | C),
    ] {
        assert_eq!(alu(&[0x90], a, b, 0), (result, flags));
        assert_eq!(alu(&[0xb8], a, b, 0), (a, flags));
    }
}

#[test]
fn sbc_borrows_through_the_carry() {
    assert_eq!(alu(&[0x98], 0x10, 0x0f, C), (0x00, Z | N | H));
    assert_eq!(alu(&[0x98], 0x00, 0xff, C), (0x00, Z | N | H | C));
    assert_eq!(alu(&[0x98], 0x05, 0x02, 0), (0x03, N));
}

#[test]
fn logic_operations_set_fixed_flags() {
    assert_eq!(alu(&[0xa0], 0xf0, 0x0f, C), (0x00, Z | H));
    assert_eq!(alu(&[0xa8], 0xff, 0x0f, N | H | C), (0xf0, 0));
    assert_eq!(alu(&[0xb0], 0x00, 0x00, N | H | C), (0x00, Z));
}

#[test]
fn immediate_alu_operations_read_the_next_byte() {
    assert_eq!(alu(&[0xc6, 0x22], 0x11, 0, 0), (0x33, 0));
    assert_eq!(alu(&[0xfe, 0x11], 0x11, 0, 0), (0x11, Z | N));
    assert_eq!(alu(&[0xe6, 0x0f], 0x3c, 0, 0), (0x0c, H));
}

#[test]
fn inc_and_dec_leave_carry_alone() {
    assert_eq!(alu(&[0x3c], 0x0f, 0, C), (0x10, H | C));
    assert_eq!(alu(&[0x3c], 0xff, 0, 0), (0x00, Z | H));
    assert_eq!(alu(&[0x3d], 0x10, 0, C), (0x0f, N | H | C));
    assert_eq!(alu(&[0x3d], 0x01, 0, 0), (0x00, Z | N));
}

#[test]
fn daa_corrects_every_bcd_addition_and_subtraction() {
    let bcd = |n: u32| (n / 10 * 16 + n % 10) as u8;
    for x in 0..100 {
        for y in 0..100 {
            let mut gb = machine(&[0x80, 0x27]);
            (gb.cpu.a, gb.cpu.b) = (bcd(x), bcd(y));
            run(&mut gb, 2);
            let sum = x + y;
            assert_eq!(gb.cpu.a, bcd(sum % 100), "{x}+{y}");
            assert_eq!(gb.cpu.f & C != 0, sum > 99);
            assert_eq!(gb.cpu.f & (Z | H), if sum % 100 == 0 { Z } else { 0 });

            let mut gb = machine(&[0x90, 0x27]);
            (gb.cpu.a, gb.cpu.b) = (bcd(x), bcd(y));
            run(&mut gb, 2);
            assert_eq!(gb.cpu.a, bcd((100 + x - y) % 100), "{x}-{y}");
            assert_eq!(gb.cpu.f & C != 0, x < y);
        }
    }
}

#[test]
fn accumulator_rotates_always_clear_zero() {
    assert_eq!(alu(&[0x07], 0x80, 0, Z), (0x01, C)); // rlca
    assert_eq!(alu(&[0x0f], 0x01, 0, 0), (0x80, C)); // rrca
    assert_eq!(alu(&[0x17], 0x80, 0, 0), (0x00, C)); // rla
    assert_eq!(alu(&[0x1f], 0x01, 0, C), (0x80, C)); // rra
}

#[test]
fn complement_and_carry_flag_operations() {
    assert_eq!(alu(&[0x2f], 0x35, 0, Z | C), (0xca, Z | N | H | C));
    assert_eq!(alu(&[0x37], 0, 0, Z | N | H), (0, Z | C));
    assert_eq!(alu(&[0x3f], 0, 0, C | H), (0, 0));
}

#[test]
fn prefixed_shifts_and_rotates() {
    let cb = |op, b, f| {
        let mut gb = machine(&[0xcb, op]);
        (gb.cpu.b, gb.cpu.f) = (b, f);
        gb.step();
        (gb.cpu.b, gb.cpu.f)
    };
    assert_eq!(cb(0x00, 0x85, 0), (0x0b, C)); // rlc
    assert_eq!(cb(0x08, 0x01, 0), (0x80, C)); // rrc
    assert_eq!(cb(0x10, 0x80, 0), (0x00, Z | C)); // rl
    assert_eq!(cb(0x18, 0x02, C), (0x81, 0)); // rr
    assert_eq!(cb(0x20, 0xc0, 0), (0x80, C)); // sla
    assert_eq!(cb(0x28, 0x81, 0), (0xc0, C)); // sra keeps the sign
    assert_eq!(cb(0x30, 0xf1, C), (0x1f, 0)); // swap
    assert_eq!(cb(0x38, 0x81, 0), (0x40, C)); // srl
}

#[test]
fn bit_res_and_set_work_on_memory() {
    let mut gb = machine(&[0xcb, 0x7e, 0xcb, 0xbe, 0xcb, 0x7e, 0xcb, 0xc6]);
    gb.cpu.set_hl(0xc200);
    gb.cpu.f = C;
    gb.bus.write(0xc200, 0x80);
    gb.step();
    assert_eq!(gb.cpu.f, H | C);
    run(&mut gb, 2);
    assert_eq!(gb.cpu.f, Z | H | C);
    gb.step();
    assert_eq!(gb.bus.read(0xc200), 0x01);
}

#[test]
fn register_loads_cover_every_pair() {
    let codes = [0u8, 1, 2, 3, 4, 5, 7];
    for to in codes {
        for from in codes {
            let mut gb = machine(&[0x40 | to << 3 | from]);
            let set = |gb: &mut GameBoy, r: u8, v: u8| match r {
                0 => gb.cpu.b = v,
                1 => gb.cpu.c = v,
                2 => gb.cpu.d = v,
                3 => gb.cpu.e = v,
                4 => gb.cpu.h = v,
                5 => gb.cpu.l = v,
                _ => gb.cpu.a = v,
            };
            let mut expected = gb.cpu.clone();
            for r in codes {
                set(&mut gb, r, 0x10 + r);
            }
            expected.clone_from(&gb.cpu);
            gb.step();
            let mut probe = gb.clone();
            probe.cpu = expected;
            set(&mut probe, to, 0x10 + from);
            probe.cpu.pc = 0xc001;
            assert_eq!(gb.cpu, probe.cpu, "ld {to}, {from}");
        }
    }
}

#[test]
fn hl_increment_and_decrement_addressing() {
    let mut gb = machine(&[0x22, 0x32, 0x2a, 0x3a]);
    gb.cpu.set_hl(0xc2ff);
    gb.cpu.a = 0x5a;
    gb.step();
    assert_eq!(gb.cpu.hl(), 0xc300);
    gb.step();
    assert_eq!(gb.cpu.hl(), 0xc2ff);
    gb.bus.write(0xc2ff, 0x77);
    gb.step();
    assert_eq!((gb.cpu.a, gb.cpu.hl()), (0x77, 0xc300));
    gb.step();
    assert_eq!((gb.cpu.a, gb.cpu.hl()), (0x5a, 0xc2ff));
}

#[test]
fn high_page_loads() {
    let mut gb = machine(&[0xe0, 0x80, 0x0e, 0x81, 0xe2, 0xf0, 0x80]);
    gb.cpu.a = 0x99;
    run(&mut gb, 3);
    assert_eq!((gb.bus.read(0xff80), gb.bus.read(0xff81)), (0x99, 0x99));
    gb.cpu.a = 0;
    gb.step();
    assert_eq!(gb.cpu.a, 0x99);
}

#[test]
fn sixteen_bit_add_keeps_zero_and_carries_from_bit_11() {
    let mut gb = machine(&[0x09, 0x09]);
    gb.cpu.set_hl(0x0fff);
    gb.cpu.set_bc(0x0001);
    gb.cpu.f = Z | N;
    gb.step();
    assert_eq!((gb.cpu.hl(), gb.cpu.f), (0x1000, Z | H));
    gb.cpu.set_hl(0xffff);
    gb.step();
    assert_eq!((gb.cpu.hl(), gb.cpu.f), (0x0000, Z | H | C));
}

#[test]
fn stack_pointer_offsets_use_low_byte_carries() {
    let mut gb = machine(&[0xe8, 0xff, 0xf8, 0x02]);
    gb.cpu.sp = 0xd000;
    gb.cpu.f = Z | N;
    gb.step();
    assert_eq!((gb.cpu.sp, gb.cpu.f), (0xcfff, 0));
    gb.step();
    assert_eq!((gb.cpu.hl(), gb.cpu.f), (0xd001, H | C));
}

#[test]
fn store_stack_pointer_is_little_endian() {
    let mut gb = machine(&[0x08, 0x00, 0xc2]);
    gb.cpu.sp = 0xbeef;
    gb.step();
    assert_eq!((gb.bus.read(0xc200), gb.bus.read(0xc201)), (0xef, 0xbe));
}

#[test]
fn push_pop_roundtrip_masks_the_flag_nibble() {
    let mut gb = machine(&[0xc5, 0xf1, 0xf5, 0xd1]);
    gb.cpu.sp = 0xdff0;
    gb.cpu.set_bc(0x12ff);
    run(&mut gb, 2);
    assert_eq!(gb.cpu.af(), 0x12f0);
    run(&mut gb, 2);
    assert_eq!((gb.cpu.de(), gb.cpu.sp), (0x12f0, 0xdff0));
}

#[test]
fn call_and_return() {
    let mut gb = machine(&[0xcd, 0x00, 0xc1]);
    gb.bus.write(0xc100, 0xc9);
    gb.cpu.sp = 0xdff0;
    gb.step();
    assert_eq!((gb.cpu.pc, gb.cpu.sp), (0xc100, 0xdfee));
    assert_eq!((gb.bus.read(0xdfee), gb.bus.read(0xdfef)), (0x03, 0xc0));
    gb.step();
    assert_eq!((gb.cpu.pc, gb.cpu.sp), (0xc003, 0xdff0));
}

#[test]
fn relative_jumps_are_signed() {
    let mut gb = machine(&[0x18, 0xfe]);
    gb.step();
    assert_eq!(gb.cpu.pc, 0xc000);
    let mut gb = machine(&[0x18, 0x7f]);
    gb.step();
    assert_eq!(gb.cpu.pc, 0xc081);
}

#[test]
fn each_condition_tests_its_flag() {
    for (op, flag, taken_when_set) in [
        (0xc2, Z, false),
        (0xca, Z, true),
        (0xd2, C, false),
        (0xda, C, true),
    ] {
        for f in [0, flag] {
            let mut gb = machine(&[op, 0x00, 0xc1]);
            gb.cpu.f = f;
            gb.step();
            let taken = gb.cpu.pc == 0xc100;
            assert_eq!(taken, (f != 0) == taken_when_set, "opcode {op:02x}");
        }
    }
}

#[test]
fn restarts_jump_to_their_vector() {
    for op in (0xc7..=0xff).step_by(8) {
        let mut gb = machine(&[op as u8]);
        gb.cpu.sp = 0xdff0;
        gb.step();
        assert_eq!(gb.cpu.pc, op & 0x38);
    }
}

#[test]
fn ei_takes_effect_after_the_next_instruction() {
    let mut gb = machine(&[0xfb, 0x00, 0x00]);
    gb.bus.write(0xffff, 0x04);
    gb.bus.write(0xff0f, 0x04);
    gb.step();
    assert!(!gb.cpu.ime);
    gb.step();
    assert_eq!(gb.cpu.pc, 0xc002);
    assert_eq!(gb.step(), 20);
    assert_eq!(gb.cpu.pc, 0x0050);
    assert!(!gb.cpu.ime);
}

#[test]
fn di_right_after_ei_wins() {
    let mut gb = machine(&[0xfb, 0xf3, 0x00, 0x00]);
    gb.bus.write(0xffff, 0x04);
    gb.bus.write(0xff0f, 0x04);
    run(&mut gb, 4);
    assert_eq!(gb.cpu.pc, 0xc004);
}

#[test]
fn interrupts_dispatch_by_priority_and_clear_their_flag() {
    for bit in 0..5 {
        let mut gb = machine(&[]);
        gb.cpu.ime = true;
        gb.cpu.sp = 0xdff0;
        gb.bus.write(0xffff, 0x1f);
        gb.bus.write(0xff0f, 0x1f << bit & 0x1f);
        gb.step();
        assert_eq!(gb.cpu.pc, 0x40 + 8 * bit);
        assert_eq!(gb.bus.read(0xff0f) & 0x1f, 0x1e << bit & 0x1f);
        assert_eq!((gb.bus.read(0xdfee), gb.bus.read(0xdfef)), (0x00, 0xc0));
    }
}

#[test]
fn reti_enables_interrupts_at_once() {
    let mut gb = machine(&[0xd9]);
    gb.cpu.sp = 0xdff0;
    gb.step();
    assert!(gb.cpu.ime);
}

#[test]
fn halt_wakes_without_ime_and_continues() {
    let mut gb = machine(&[0x76, 0x3c]);
    gb.bus.write(0xffff, 0x04);
    gb.cpu.a = 0;
    run(&mut gb, 10);
    assert!(gb.cpu.halted);
    gb.bus.write(0xff0f, 0x04);
    gb.step();
    assert!(!gb.cpu.halted);
    assert_eq!((gb.cpu.a, gb.cpu.pc), (1, 0xc002));
}

#[test]
fn halt_bug_reads_the_next_byte_twice() {
    let mut gb = machine(&[0x76, 0x3c, 0x00]);
    gb.bus.write(0xffff, 0x04);
    gb.bus.write(0xff0f, 0x04);
    gb.cpu.a = 0;
    run(&mut gb, 3);
    assert_eq!((gb.cpu.a, gb.cpu.pc), (2, 0xc002));
}

#[test]
fn stop_sleeps_until_a_button_is_pressed() {
    let mut gb = machine(&[0x10, 0x00, 0x3c]);
    gb.cpu.a = 0;
    run(&mut gb, 20);
    assert!(gb.cpu.stopped);
    assert_eq!(gb.cpu.a, 0);
    gb.set_buttons(0x80);
    run(&mut gb, 2);
    assert_eq!(gb.cpu.a, 1);
}

#[test]
fn undefined_opcodes_lock_the_cpu() {
    for op in [
        0xd3, 0xdb, 0xdd, 0xe3, 0xe4, 0xeb, 0xec, 0xed, 0xf4, 0xfc, 0xfd,
    ] {
        let mut gb = machine(&[op, 0x3c]);
        gb.cpu.a = 0;
        run(&mut gb, 5);
        assert!(gb.cpu.locked, "opcode {op:02x}");
        assert_eq!(gb.cpu.a, 0);
    }
}
