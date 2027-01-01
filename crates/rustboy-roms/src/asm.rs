//! A small two-pass SM83 assembler for 32 KiB ROMs.
//!
//! Syntax follows common Game Boy conventions: `label:`, `.local:`, `NAME equ
//! value`, `[mem]` operands, `$hex` and `%binary` numbers and `;` comments.
//! Directives:
//!
//! | directive | effect |
//! |---|---|
//! | `org ADDR` | continue at a higher address |
//! | `db a, "text", …` / `dw a, …` | bytes / little-endian words |
//! | `ds N` | N zero bytes |
//! | `px "..1233.."` | one tile row: eight pixels of colour 0 (`.`) to 3 |
//! | `rsset ADDR`, `NAME rb N` | lay out variables in RAM |

use std::collections::HashMap;
use std::fmt;

pub const ROM_SIZE: usize = 0x8000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsmError {
    pub file: String,
    pub line: usize,
    pub message: String,
}

impl fmt::Display for AsmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.file, self.line, self.message)
    }
}

impl std::error::Error for AsmError {}

type Result<T> = std::result::Result<T, String>;

/// Assembles named sources, in order, into one zero-filled ROM image.
pub fn assemble(sources: &[(&str, &str)]) -> std::result::Result<Vec<u8>, AsmError> {
    let mut asm = Assembler::default();
    // The first pass only needs sizes, so unknown symbols read as 0 there.
    for resolving in [false, true] {
        asm.start_pass(resolving);
        for (file, source) in sources {
            for (index, line) in source.lines().enumerate() {
                asm.line(line).map_err(|message| AsmError {
                    file: (*file).to_owned(),
                    line: index + 1,
                    message,
                })?;
            }
        }
    }
    Ok(asm.rom)
}

#[derive(Default)]
struct Assembler {
    rom: Vec<u8>,
    pc: usize,
    symbols: HashMap<String, i64>,
    /// Last global label, which prefixes `.local` names.
    scope: String,
    /// Next address handed out by `rb`.
    ram: i64,
    resolving: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Operand {
    /// Encoding order B C D E H L [HL] A.
    R8(u8),
    /// BC DE HL SP.
    R16(u8),
    Af,
    /// NZ and Z and NC; plain `c` parses as a register.
    Condition(u8),
    /// [BC] [DE] [HL+] [HL-].
    Indirect(u8),
    HighC,
    Memory(i64),
    SpOffset(i64),
    Value(i64),
}

impl Assembler {
    fn start_pass(&mut self, resolving: bool) {
        self.rom = vec![0; ROM_SIZE];
        self.pc = 0;
        self.ram = 0;
        self.scope.clear();
        self.resolving = resolving;
    }

    fn line(&mut self, line: &str) -> Result<()> {
        let mut rest = strip_comment(line).trim();
        if let Some((label, tail)) = rest.split_once(':')
            && is_symbol(label.trim())
        {
            self.define_label(label.trim())?;
            rest = tail.trim();
        }
        if rest.is_empty() {
            return Ok(());
        }
        let (word, args) = split_word(rest);
        let (second, tail) = split_word(args);
        match second {
            "equ" => {
                let value = self.eval_known(tail)?;
                return self.define(word, value);
            }
            "rb" => {
                let address = self.ram;
                self.ram += self.eval_known(tail)?;
                return self.define(word, address);
            }
            _ => {}
        }
        match word {
            "org" => {
                let target = self.eval_known(args)? as usize;
                if target < self.pc {
                    return Err(format!("org ${target:04x} is below ${:04x}", self.pc));
                }
                self.pc = target;
                Ok(())
            }
            "rsset" => {
                self.ram = self.eval_known(args)?;
                Ok(())
            }
            "ds" => {
                let count = self.eval_known(args)?;
                (0..count).try_for_each(|_| self.emit(0))
            }
            "db" => {
                for arg in split_args(args) {
                    if let Some(text) = quoted(arg) {
                        text.bytes().try_for_each(|b| self.emit(b))?;
                    } else {
                        let value = self.eval(arg)?;
                        self.emit(byte(value)?)?;
                    }
                }
                Ok(())
            }
            "dw" => {
                for arg in split_args(args) {
                    let value = self.eval(arg)?;
                    self.emit_word(value)?;
                }
                Ok(())
            }
            "px" => self.tile_row(args),
            mnemonic => {
                let operands = split_args(args)
                    .into_iter()
                    .map(|arg| self.operand(arg))
                    .collect::<Result<Vec<_>>>()?;
                self.instruction(mnemonic, &operands)
            }
        }
    }

    fn define_label(&mut self, name: &str) -> Result<()> {
        if !name.starts_with('.') {
            self.scope = name.to_owned();
        }
        self.define(name, self.pc as i64)
    }

    fn define(&mut self, name: &str, value: i64) -> Result<()> {
        if !is_symbol(name) {
            return Err(format!("bad symbol name `{name}`"));
        }
        let key = self.qualify(name);
        match self.symbols.insert(key, value) {
            Some(_) if !self.resolving => Err(format!("`{name}` is already defined")),
            Some(old) if old != value => Err(format!("`{name}` moved between passes")),
            _ => Ok(()),
        }
    }

    fn qualify(&self, name: &str) -> String {
        if name.starts_with('.') {
            format!("{}{name}", self.scope)
        } else {
            name.to_owned()
        }
    }

    fn emit(&mut self, value: u8) -> Result<()> {
        let slot = self.rom.get_mut(self.pc).ok_or("ROM is full")?;
        *slot = value;
        self.pc += 1;
        Ok(())
    }

    fn emit_word(&mut self, value: i64) -> Result<()> {
        for b in word(value)?.to_le_bytes() {
            self.emit(b)?;
        }
        Ok(())
    }

    fn tile_row(&mut self, arg: &str) -> Result<()> {
        let pixels = quoted(arg).filter(|p| p.len() == 8);
        let pixels = pixels.ok_or("px needs a string of eight pixels")?;
        let (mut low, mut high) = (0u8, 0u8);
        for pixel in pixels.bytes() {
            let color = match pixel {
                b'.' => 0,
                b'1'..=b'3' => pixel - b'0',
                _ => return Err("pixels are `.`, 1, 2 or 3".into()),
            };
            low = low << 1 | color & 1;
            high = high << 1 | color >> 1;
        }
        self.emit(low)?;
        self.emit(high)
    }

    /// Evaluates an expression that must not depend on later definitions.
    fn eval_known(&self, text: &str) -> Result<i64> {
        Expression::new(self, text, true).parse()
    }

    fn eval(&self, text: &str) -> Result<i64> {
        Expression::new(self, text, self.resolving).parse()
    }

    fn operand(&self, text: &str) -> Result<Operand> {
        use Operand::*;
        Ok(match text {
            "b" => R8(0),
            "c" => R8(1),
            "d" => R8(2),
            "e" => R8(3),
            "h" => R8(4),
            "l" => R8(5),
            "[hl]" => R8(6),
            "a" => R8(7),
            "bc" => R16(0),
            "de" => R16(1),
            "hl" => R16(2),
            "sp" => R16(3),
            "af" => Af,
            "nz" => Condition(0),
            "z" => Condition(1),
            "nc" => Condition(2),
            "[bc]" => Indirect(0),
            "[de]" => Indirect(1),
            "[hl+]" => Indirect(2),
            "[hl-]" => Indirect(3),
            "[c]" => HighC,
            _ => {
                if let Some(inner) = text.strip_prefix('[') {
                    let inner = inner.strip_suffix(']').ok_or("missing `]`")?;
                    Memory(self.eval(inner)?)
                } else if let Some(offset) = text.strip_prefix("sp")
                    && offset.trim_start().starts_with(['+', '-'])
                {
                    SpOffset(self.eval(&format!("0{offset}"))?)
                } else {
                    Value(self.eval(text)?)
                }
            }
        })
    }

    fn instruction(&mut self, mnemonic: &str, operands: &[Operand]) -> Result<()> {
        use Operand::*;
        if let Some(operation) = position(
            &["add", "adc", "sub", "sbc", "and", "xor", "or", "cp"],
            mnemonic,
        ) {
            match *operands {
                [R8(7), R8(r)] | [R8(r)] => return self.emit(0x80 | operation << 3 | r),
                [R8(7), Value(n)] | [Value(n)] => {
                    self.emit(0xc6 | operation << 3)?;
                    return self.emit(byte(n)?);
                }
                _ => {}
            }
        }
        if let Some(operation) = position(
            &["rlc", "rrc", "rl", "rr", "sla", "sra", "swap", "srl"],
            mnemonic,
        ) && let [R8(r)] = *operands
        {
            self.emit(0xcb)?;
            return self.emit(operation << 3 | r);
        }
        if let Some(operation) = position(&["bit", "res", "set"], mnemonic)
            && let [Value(bit @ 0..=7), R8(r)] = *operands
        {
            self.emit(0xcb)?;
            return self.emit((operation + 1) << 6 | (bit as u8) << 3 | r);
        }
        match (mnemonic, operands) {
            ("nop", []) => self.emit(0x00),
            ("stop", []) => self.emit_word(0x0010),
            ("halt", []) => self.emit(0x76),
            ("di", []) => self.emit(0xf3),
            ("ei", []) => self.emit(0xfb),
            ("rlca", []) => self.emit(0x07),
            ("rrca", []) => self.emit(0x0f),
            ("rla", []) => self.emit(0x17),
            ("rra", []) => self.emit(0x1f),
            ("daa", []) => self.emit(0x27),
            ("cpl", []) => self.emit(0x2f),
            ("scf", []) => self.emit(0x37),
            ("ccf", []) => self.emit(0x3f),
            ("ret", []) => self.emit(0xc9),
            ("reti", []) => self.emit(0xd9),
            ("ret", [cc]) => self.emit(0xc0 | condition(*cc)? << 3),
            ("rst", [Value(n)]) if n & !0x38 == 0 => self.emit(0xc7 | *n as u8),

            ("jp", [R16(2)]) => self.emit(0xe9),
            ("jp", [Value(n)]) => self.emit_wide(0xc3, *n),
            ("jp", [cc, Value(n)]) => self.emit_wide(0xc2 | condition(*cc)? << 3, *n),
            ("call", [Value(n)]) => self.emit_wide(0xcd, *n),
            ("call", [cc, Value(n)]) => self.emit_wide(0xc4 | condition(*cc)? << 3, *n),
            ("jr", [Value(n)]) => self.emit_relative(0x18, *n),
            ("jr", [cc, Value(n)]) => self.emit_relative(0x20 | condition(*cc)? << 3, *n),

            ("push", [R16(r @ 0..=2)]) => self.emit(0xc5 | r << 4),
            ("push", [Af]) => self.emit(0xf5),
            ("pop", [R16(r @ 0..=2)]) => self.emit(0xc1 | r << 4),
            ("pop", [Af]) => self.emit(0xf1),

            ("inc", [R8(r)]) => self.emit(0x04 | r << 3),
            ("dec", [R8(r)]) => self.emit(0x05 | r << 3),
            ("inc", [R16(r)]) => self.emit(0x03 | r << 4),
            ("dec", [R16(r)]) => self.emit(0x0b | r << 4),
            ("add", [R16(2), R16(r)]) => self.emit(0x09 | r << 4),
            ("add", [R16(3), Value(n)]) => {
                self.emit(0xe8)?;
                self.emit(offset(*n)?)
            }

            // [HL] on both sides would encode HALT.
            ("ld", [R8(6), R8(6)]) => Err("ld [hl], [hl] does not exist".into()),
            ("ld", [R8(to), R8(from)]) => self.emit(0x40 | to << 3 | from),
            ("ld", [R8(r), Value(n)]) => {
                self.emit(0x06 | r << 3)?;
                self.emit(byte(*n)?)
            }
            ("ld", [R16(r), Value(n)]) => self.emit_wide(0x01 | r << 4, *n),
            ("ld", [Indirect(r), R8(7)]) => self.emit(0x02 | r << 4),
            ("ld", [R8(7), Indirect(r)]) => self.emit(0x0a | r << 4),
            ("ld", [Memory(n), R8(7)]) => self.emit_wide(0xea, *n),
            ("ld", [R8(7), Memory(n)]) => self.emit_wide(0xfa, *n),
            ("ld", [Memory(n), R16(3)]) => self.emit_wide(0x08, *n),
            ("ld", [R16(3), R16(2)]) => self.emit(0xf9),
            ("ld", [R16(2), SpOffset(n)]) => {
                self.emit(0xf8)?;
                self.emit(offset(*n)?)
            }
            ("ldh", [HighC, R8(7)]) => self.emit(0xe2),
            ("ldh", [R8(7), HighC]) => self.emit(0xf2),
            ("ldh", [Memory(n), R8(7)]) => self.emit_high(0xe0, *n),
            ("ldh", [R8(7), Memory(n)]) => self.emit_high(0xf0, *n),
            _ => Err(format!(
                "no such instruction: `{mnemonic}` with {operands:?}"
            )),
        }
    }

    fn emit_wide(&mut self, opcode: u8, value: i64) -> Result<()> {
        self.emit(opcode)?;
        self.emit_word(value)
    }

    fn emit_high(&mut self, opcode: u8, address: i64) -> Result<()> {
        if self.resolving && !(0xff00..=0xffff).contains(&address) {
            return Err(format!("ldh address ${address:04x} is outside $ff00-$ffff"));
        }
        self.emit(opcode)?;
        self.emit(address as u8)
    }

    fn emit_relative(&mut self, opcode: u8, target: i64) -> Result<()> {
        let distance = if self.resolving {
            target - (self.pc as i64 + 2)
        } else {
            0
        };
        let distance = i8::try_from(distance)
            .map_err(|_| format!("jr target is {distance} bytes away; use jp"))?;
        self.emit(opcode)?;
        self.emit(distance as u8)
    }
}

fn condition(operand: Operand) -> Result<u8> {
    match operand {
        Operand::Condition(index) => Ok(index),
        Operand::R8(1) => Ok(3),
        _ => Err("expected a condition: nz, z, nc or c".into()),
    }
}

fn position(names: &[&str], name: &str) -> Option<u8> {
    names.iter().position(|&n| n == name).map(|i| i as u8)
}

fn byte(value: i64) -> Result<u8> {
    if (-128..=255).contains(&value) {
        Ok(value as u8)
    } else {
        Err(format!("{value} does not fit in a byte"))
    }
}

fn word(value: i64) -> Result<u16> {
    if (-32768..=65535).contains(&value) {
        Ok(value as u16)
    } else {
        Err(format!("{value} does not fit in a word"))
    }
}

fn offset(value: i64) -> Result<u8> {
    i8::try_from(value)
        .map(|v| v as u8)
        .map_err(|_| format!("offset {value} is outside -128..=127"))
}

fn is_symbol_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn is_symbol(name: &str) -> bool {
    let plain = name.strip_prefix('.').unwrap_or(name);
    !plain.is_empty()
        && !plain.starts_with(|c: char| c.is_ascii_digit())
        && plain.chars().all(is_symbol_char)
}

fn strip_comment(line: &str) -> &str {
    let mut in_string = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_string = !in_string,
            ';' if !in_string => return &line[..i],
            _ => {}
        }
    }
    line
}

fn split_word(text: &str) -> (&str, &str) {
    match text.split_once(char::is_whitespace) {
        Some((word, rest)) => (word, rest.trim()),
        None => (text, ""),
    }
}

/// Splits on commas outside strings.
fn split_args(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut in_string = false;
    text.split(|c| {
        in_string ^= c == '"';
        c == ',' && !in_string
    })
    .map(str::trim)
    .collect()
}

fn quoted(text: &str) -> Option<&str> {
    text.strip_prefix('"')?.strip_suffix('"')
}

/// Recursive-descent evaluator: `|` < `&` < `<< >>` < `+ -` < `* /` < unary.
struct Expression<'a> {
    asm: &'a Assembler,
    rest: &'a str,
    /// Report undefined symbols instead of reading them as 0.
    strict: bool,
}

impl<'a> Expression<'a> {
    fn new(asm: &'a Assembler, text: &'a str, strict: bool) -> Self {
        Self {
            asm,
            rest: text.trim(),
            strict,
        }
    }

    fn parse(mut self) -> Result<i64> {
        let value = self.binary(0)?;
        if self.rest.is_empty() {
            Ok(value)
        } else {
            Err(format!("unexpected `{}`", self.rest))
        }
    }

    fn accept(&mut self, token: &str) -> bool {
        match self.rest.strip_prefix(token) {
            Some(rest) => {
                self.rest = rest.trim_start();
                true
            }
            None => false,
        }
    }

    fn binary(&mut self, level: usize) -> Result<i64> {
        const LEVELS: [&[&str]; 5] = [&["|"], &["&"], &["<<", ">>"], &["+", "-"], &["*", "/"]];
        let Some(operators) = LEVELS.get(level) else {
            return self.unary();
        };
        let mut left = self.binary(level + 1)?;
        while let Some(&operator) = operators.iter().find(|op| self.rest.starts_with(**op)) {
            self.accept(operator);
            let right = self.binary(level + 1)?;
            left = match operator {
                "|" => left | right,
                "&" => left & right,
                "<<" => left << (right & 31),
                ">>" => left >> (right & 31),
                "+" => left + right,
                "-" => left - right,
                "*" => left * right,
                _ if right == 0 => return Err("division by zero".into()),
                _ => left / right,
            };
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<i64> {
        if self.accept("-") {
            return Ok(-self.unary()?);
        }
        if self.accept("+") {
            return self.unary();
        }
        if self.accept("(") {
            let value = self.binary(0)?;
            return if self.accept(")") {
                Ok(value)
            } else {
                Err("missing `)`".into())
            };
        }
        for (prefix, radix) in [("$", 16), ("%", 2)] {
            if let Some(rest) = self.rest.strip_prefix(prefix) {
                self.rest = rest;
                return self.number(radix);
            }
        }
        if self.rest.starts_with(|c: char| c.is_ascii_digit()) {
            return self.number(10);
        }
        self.symbol()
    }

    fn take_while(&mut self, accept: impl Fn(char) -> bool) -> &'a str {
        let end = self.rest.find(|c| !accept(c)).unwrap_or(self.rest.len());
        let (token, rest) = self.rest.split_at(end);
        self.rest = rest.trim_start();
        token
    }

    fn number(&mut self, radix: u32) -> Result<i64> {
        let digits = self.take_while(is_symbol_char);
        i64::from_str_radix(digits, radix).map_err(|_| format!("bad number `{digits}`"))
    }

    fn symbol(&mut self) -> Result<i64> {
        let name = self.take_while(|c| is_symbol_char(c) || c == '.');
        if name.is_empty() {
            return Err(format!("expected a value at `{}`", self.rest));
        }
        if matches!(name, "low" | "high") && self.rest.starts_with('(') {
            let value = self.unary()?;
            return Ok(if name == "low" { value } else { value >> 8 } & 0xff);
        }
        match self.asm.symbols.get(&self.asm.qualify(name)) {
            Some(&value) => Ok(value),
            None if self.strict => Err(format!("undefined symbol `{name}`")),
            None => Ok(0),
        }
    }
}
