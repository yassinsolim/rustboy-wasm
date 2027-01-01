use rustboy_core::debug::disassemble;
use rustboy_roms::asm::assemble;

fn bytes(source: &str, len: usize) -> Vec<u8> {
    assemble(&[("test", source)]).unwrap()[..len].to_vec()
}

fn error(source: &str) -> String {
    assemble(&[("test", source)]).unwrap_err().to_string()
}

/// Every opcode survives disassembling and assembling again.
#[test]
fn roundtrips_the_whole_instruction_set() {
    let all = (0..=255u8)
        .map(|op| [op, 0x12, 0xc3])
        .chain((0..=255u8).map(|op| [0xcb, op, 0]));
    for code in all {
        let line = disassemble(|a| code.get(usize::from(a)).copied().unwrap_or(0), 0);
        let len = usize::from(line.len);
        if line.text == "stop" {
            continue; // its padding byte is always 0
        }
        assert_eq!(bytes(&line.text, len), code[..len], "{}", line.text);
    }
}

#[test]
fn labels_resolve_forwards_and_locals_are_scoped() {
    let source = "
One:
  jr .end
.end:
  ret
Two:
  jp One.end
.end:
  jr .end
";
    assert_eq!(
        bytes(source, 8),
        [0x18, 0x00, 0xc9, 0xc3, 0x02, 0x00, 0x18, 0xfe]
    );
}

#[test]
fn data_directives() {
    let source =
        "SIZE equ 2\n org 4\n db 1, \"AB\", SIZE + 1\n dw $1234\n ds SIZE\n px \"0.123...\"\n";
    let rom = assemble(&[("test", source)]);
    // `0` is not a pixel character.
    assert!(rom.is_err());
    let rom = bytes(&source.replace("0.123", "..123"), 14);
    assert_eq!(rom[4..12], [1, b'A', b'B', 3, 0x34, 0x12, 0, 0]);
    // Columns 2-4 hold colours 1, 2, 3.
    assert_eq!(rom[12..14], [0b0010_1000, 0b0001_1000]);
}

#[test]
fn errors_name_the_file_and_line() {
    assert!(error("nop\n frobnicate a").starts_with("test:2:"));
    assert!(error(" jp Nowhere").contains("Nowhere"));
    assert!(error("A1:\nA1:\n nop").starts_with("test:2:"));
    assert!(error(" ld a, 300").starts_with("test:1:"));
}

#[test]
fn far_relative_jumps_and_backward_org_are_rejected() {
    assert!(error("Top:\n ds 200\n jr Top").contains("jr target"));
    assert!(error(" org $10\n org $0f").contains("below"));
}
