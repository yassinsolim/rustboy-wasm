import { readFileSync } from "node:fs";
import { beforeEach, describe, expect, it } from "vitest";
import { Emulator } from "../src/core.ts";
import { BUTTON } from "../src/input.ts";

const wasm = new WebAssembly.Module(readFileSync(new URL("../src/wasm/rustboy.wasm", import.meta.url)));
const published = ["star-breaker", "brick-blitz", "sprite-lab"].map(
  (id) => new Uint8Array(readFileSync(new URL(`../../roms/${id}.gb`, import.meta.url))),
);

let emulator: Emulator;
beforeEach(() => {
  emulator = new Emulator(new WebAssembly.Instance(wasm));
});

function run(frames: number, buttons = 0): void {
  emulator.setButtons(buttons);
  for (let i = 0; i < frames; i++) emulator.runFrame();
}

/** A 32 KiB MBC1 cartridge with 8 KiB of battery RAM that loops forever. */
function batteryRom(): Uint8Array {
  const rom = new Uint8Array(0x8000);
  rom.set([0x18, 0xfe], 0x100);
  rom[0x147] = 0x03;
  rom[0x149] = 0x02;
  return rom;
}

describe("Emulator through WebAssembly", () => {
  it("contains exactly the ROM files in roms/", () => {
    published.forEach((rom, i) => expect(Buffer.compare(emulator.homebrew(i), rom)).toBe(0));
  });

  it.each([0, 1, 2])("boots homebrew %i and draws a picture", (index) => {
    const info = emulator.loadRom(emulator.homebrew(index));
    expect(info).toMatchObject({ checksumOk: true, battery: false, requiresColor: false });
    run(70);
    const colors = new Set(new Uint32Array(emulator.screen().slice().buffer));
    expect(colors.size).toBeGreaterThanOrEqual(3);
  });

  it("applies the palette as opaque RGBA", () => {
    emulator.loadRom(batteryRom());
    emulator.setPalette([0x123456, 0, 0, 0]);
    run(2);
    expect([...emulator.screen().slice(0, 4)]).toEqual([0x12, 0x34, 0x56, 0xff]);
  });

  it("explains a bad file and keeps the old cartridge running", () => {
    emulator.loadRom(emulator.homebrew(0));
    const before = emulator.saveState();
    expect(() => emulator.loadRom(new Uint8Array(10))).toThrow(/too small/);
    expect(() => emulator.loadRom(new Uint8Array(0))).toThrow();
    expect(Buffer.compare(emulator.saveState(), before)).toBe(0);
  });

  it("steps one instruction and disassembles at PC", () => {
    const rom = new Uint8Array(0x8000);
    rom.set([0x3e, 0x42, 0x00], 0x100);
    emulator.loadRom(rom);
    expect(emulator.inspect()).toMatchObject({ pc: 0x100, af: 0x01b0, sp: 0xfffe });
    expect(emulator.inspect().code[0]).toMatchObject({ address: 0x100, bytes: [0x3e, 0x42] });
    emulator.step();
    const after = emulator.inspect();
    expect(after.pc).toBe(0x102);
    expect(after.af >> 8).toBe(0x42);
  });

  it("replays identically from a saved state", () => {
    emulator.loadRom(emulator.homebrew(0));
    run(60);
    run(4, BUTTON.start);
    run(60);
    const state = emulator.saveState();
    run(90, BUTTON.left | BUTTON.a);
    const expected = emulator.saveState();
    emulator.loadState(state);
    run(90, BUTTON.left | BUTTON.a);
    expect(Buffer.compare(emulator.saveState(), expected)).toBe(0);
  });

  it("refuses a state from another game without changing anything", () => {
    emulator.loadRom(emulator.homebrew(1));
    const foreign = emulator.saveState();
    emulator.loadRom(emulator.homebrew(0));
    run(10);
    const before = emulator.saveState();
    expect(() => emulator.loadState(foreign)).toThrow();
    expect(() => emulator.loadState(before.slice(0, 100))).toThrow();
    expect(Buffer.compare(emulator.saveState(), before)).toBe(0);
  });

  it("produces about 738 stereo frames of audio per video frame, and hands them over once", () => {
    emulator.loadRom(emulator.homebrew(2));
    run(60); // past start-up, where switching the LCD on makes one short frame
    emulator.takeAudio();
    run(10);
    const frames = emulator.takeAudio().length / 2;
    expect(Math.abs(frames - 7384)).toBeLessThan(20);
    expect(emulator.takeAudio()).toHaveLength(0);
  });

  it("round-trips battery RAM and returns null without a battery", () => {
    emulator.loadRom(emulator.homebrew(0));
    expect(emulator.exportBattery()).toBeNull();
    emulator.loadRom(batteryRom());
    const save = Uint8Array.from({ length: 0x2000 }, (_, i) => i & 0xff);
    expect(emulator.importBattery(save)).toBe(true);
    expect(Buffer.compare(emulator.exportBattery()!, save)).toBe(0);
    expect(emulator.importBattery(new Uint8Array(5))).toBe(false);
  });
});
