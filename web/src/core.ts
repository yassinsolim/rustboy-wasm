/** Typed wrapper around the WebAssembly exports of `crates/rustboy-wasm`. */

interface Exports {
  memory: WebAssembly.Memory;
  input_buffer(length: number): number;
  output_ptr(): number;
  homebrew_rom(index: number): number;
  load_rom(): number;
  cartridge_info(): number;
  run_frame(): number;
  rewind_frame(): number;
  rewind_len(): number;
  set_color_correction(on: number): void;
  step(): number;
  reset(): void;
  set_buttons(mask: number): void;
  set_palette(c0: number, c1: number, c2: number, c3: number): void;
  render_screen(): number;
  render_atlas(): number;
  render_atlas_bank(bank: number): number;
  audio_len(): number;
  audio_ptr(): number;
  clear_audio(): void;
  save_state(): number;
  load_state(): number;
  export_battery(unixSeconds: number): number;
  import_battery(unixSeconds: number): number;
  inspect(): number;
}

export const SCREEN = { width: 160, height: 144 } as const;
export const ATLAS = { width: 128, height: 192 } as const;
export const FRAME_RATE = 4_194_304 / 70_224;
export const SAMPLE_RATE = 44_100;

export interface CartridgeInfo {
  title: string;
  mapper: string;
  battery: boolean;
  color: boolean;
  requiresColor: boolean;
  checksumOk: boolean;
  /** Identifies the ROM for saves. */
  id: string;
}

export interface Instruction {
  address: number;
  bytes: number[];
  text: string;
}

export interface Sprite {
  index: number;
  y: number;
  x: number;
  tile: number;
  attributes: number;
}

export interface Inspection {
  af: number;
  bc: number;
  de: number;
  hl: number;
  sp: number;
  pc: number;
  ime: boolean;
  status: "running" | "halted" | "stopped" | "locked";
  cycles: number;
  bank: number;
  lcdc: number;
  stat: number;
  scy: number;
  scx: number;
  ly: number;
  lyc: number;
  div: number;
  tima: number;
  if: number;
  ie: number;
  channels: [number, number, number, number];
  code: Instruction[];
  sprites: Sprite[];
}

const now = () => Date.now() / 1000;

export class Emulator {
  readonly #wasm: Exports;
  readonly #decoder = new TextDecoder();

  constructor(instance: WebAssembly.Instance) {
    this.#wasm = instance.exports as unknown as Exports;
  }

  static async load(url: string): Promise<Emulator> {
    const { instance } = await WebAssembly.instantiateStreaming(fetch(url));
    return new Emulator(instance);
  }

  homebrew(index: number): Uint8Array {
    return this.#output(this.#wasm.homebrew_rom(index));
  }

  /** Throws with a readable message and keeps the old cartridge on failure. */
  loadRom(rom: Uint8Array): CartridgeInfo {
    this.#send(rom);
    this.#check(this.#wasm.load_rom());
    return this.#json<CartridgeInfo>(this.#wasm.cartridge_info());
  }

  runFrame(): number {
    return this.#wasm.run_frame();
  }

  rewindFrame(): boolean {
    return this.#wasm.rewind_frame() !== 0;
  }

  rewindLen(): number {
    return this.#wasm.rewind_len();
  }

  setColorCorrection(on: boolean): void {
    this.#wasm.set_color_correction(on ? 1 : 0);
  }

  step(): number {
    return this.#wasm.step();
  }

  reset(): void {
    this.#wasm.reset();
  }

  setButtons(mask: number): void {
    this.#wasm.set_buttons(mask);
  }

  setPalette(shades: readonly [number, number, number, number]): void {
    this.#wasm.set_palette(...shades);
  }

  /** RGBA view into WebAssembly memory; valid until the next call. */
  screen(): Uint8Array<ArrayBuffer> {
    const pointer = this.#wasm.render_screen();
    return this.#view(pointer, SCREEN.width * SCREEN.height * 4);
  }

  /** RGBA view into WebAssembly memory; valid until the next call. */
  atlas(bank = 0): Uint8Array<ArrayBuffer> {
    const pointer = bank === 0 ? this.#wasm.render_atlas() : this.#wasm.render_atlas_bank(bank);
    return this.#view(pointer, ATLAS.width * ATLAS.height * 4);
  }

  /** Removes and returns the buffered interleaved stereo samples. */
  takeAudio(): Float32Array<ArrayBuffer> {
    const length = this.#wasm.audio_len();
    const pointer = this.#wasm.audio_ptr();
    const samples = new Float32Array(this.#wasm.memory.buffer as ArrayBuffer, pointer, length).slice();
    this.#wasm.clear_audio();
    return samples;
  }

  dropAudio(): void {
    this.#wasm.clear_audio();
  }

  saveState(): Uint8Array {
    return this.#output(this.#wasm.save_state());
  }

  /** Throws with a readable message and changes nothing on failure. */
  loadState(state: Uint8Array): void {
    this.#send(state);
    this.#check(this.#wasm.load_state());
  }

  /** Battery-backed RAM, or null when the cartridge has none. */
  exportBattery(): Uint8Array | null {
    const length = this.#wasm.export_battery(now());
    return length > 0 ? this.#output(length) : null;
  }

  importBattery(save: Uint8Array): boolean {
    this.#send(save);
    return this.#wasm.import_battery(now()) !== 0;
  }

  inspect(): Inspection {
    return this.#json<Inspection>(this.#wasm.inspect());
  }

  #view(pointer: number, length: number): Uint8Array<ArrayBuffer> {
    return new Uint8Array(this.#wasm.memory.buffer as ArrayBuffer, pointer, length);
  }

  #send(data: Uint8Array): void {
    const pointer = this.#wasm.input_buffer(data.length);
    this.#view(pointer, data.length).set(data);
  }

  #output(length: number): Uint8Array {
    return this.#view(this.#wasm.output_ptr(), length).slice();
  }

  #check(errorLength: number): void {
    if (errorLength > 0) throw new Error(this.#decoder.decode(this.#output(errorLength)));
  }

  #json<T>(length: number): T {
    return JSON.parse(this.#decoder.decode(this.#output(length))) as T;
  }
}
