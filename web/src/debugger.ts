import { ATLAS, type Emulator, type Inspection } from "./core.ts";
import { hex, spriteFlags, tileAddress } from "./format.ts";

const WORDS = ["af", "bc", "de", "hl", "sp", "pc"] as const;
const BYTES = ["ly", "lyc", "lcdc", "stat", "scx", "scy", "if", "ie"] as const;
const FLAGS = [["Z", 0x80], ["N", 0x40], ["H", 0x20], ["C", 0x10]] as const;
const CHANNELS = ["Pulse 1", "Pulse 2", "Wave", "Noise"] as const;

function byId<T extends HTMLElement>(id: string): T {
  return document.getElementById(id) as T;
}

/** Text that is only written to the page when it changes. */
function setText(element: HTMLElement, text: string): void {
  if (element.textContent !== text) element.textContent = text;
}

/** Renders the machine state into the debugger panel. */
export class DebugView {
  readonly #registers = new Map<string, HTMLElement>();
  readonly #flags = new Map<string, HTMLElement>();
  readonly #meters: HTMLMeterElement[] = [];
  readonly #code = byId<HTMLOListElement>("code");
  readonly #sprites = byId<HTMLTableSectionElement>("sprites");
  readonly #atlas = byId<HTMLCanvasElement>("atlas");
  readonly #atlasContext = this.#atlas.getContext("2d")!;
  #atlasBank = 0;

  constructor() {
    document.querySelectorAll<HTMLElement>("#atlas-bank button").forEach((button) => {
      button.addEventListener("click", () => {
        this.#atlasBank = Number(button.dataset.bank) || 0;
        document.querySelectorAll<HTMLElement>("#atlas-bank button").forEach((b) => {
          b.setAttribute("aria-pressed", String(b === button));
        });
      });
    });
    for (const name of [...WORDS, ...BYTES]) {
      const pair = document.createElement("div");
      const term = document.createElement("dt");
      const value = document.createElement("dd");
      term.textContent = name.toUpperCase();
      value.dataset.register = name;
      pair.append(term, value);
      byId("registers").append(pair);
      this.#registers.set(name, value);
    }
    for (const name of [...FLAGS.map(([flag]) => flag), "IME"]) {
      const pill = document.createElement("span");
      pill.textContent = name;
      byId("flags").append(pill);
      this.#flags.set(name, pill);
    }
    for (const name of CHANNELS) {
      const label = document.createElement("label");
      const meter = document.createElement("meter");
      meter.max = 15;
      label.append(name, meter);
      byId("meters").append(label);
      this.#meters.push(meter);
    }
    this.#atlas.addEventListener("pointermove", (event) => {
      const scale = ATLAS.width / this.#atlas.clientWidth;
      const column = Math.min(15, Math.max(0, Math.floor((event.offsetX * scale) / 8)));
      const row = Math.min(23, Math.max(0, Math.floor((event.offsetY * scale) / 8)));
      byId("tile-info").textContent = tileAddress(row * 16 + column);
    });
  }

  update(emulator: Emulator, paused: boolean): void {
    const state = emulator.inspect();
    for (const name of WORDS) setText(this.#registers.get(name)!, hex(state[name], 4));
    for (const name of BYTES) setText(this.#registers.get(name)!, hex(state[name], 2));
    for (const [name, bit] of FLAGS) this.#flag(name, (state.af & bit) !== 0);
    this.#flag("IME", state.ime);
    const condition = state.status === "running" ? "" : `, CPU ${state.status}`;
    setText(byId("cpu-status"), `${paused ? "Paused" : "Running"}${condition}, ROM bank ${state.bank}`);
    state.channels.forEach((level, i) => (this.#meters[i]!.value = level));
    this.#updateCode(state);
    this.#updateSprites(state);
    const pixels = new Uint8ClampedArray(emulator.atlas(this.#atlasBank));
    this.#atlasContext.putImageData(new ImageData(pixels, ATLAS.width, ATLAS.height), 0, 0);
  }

  #flag(name: string, on: boolean): void {
    this.#flags.get(name)!.classList.toggle("on", on);
  }

  #updateCode(state: Inspection): void {
    while (this.#code.children.length < state.code.length) {
      const row = document.createElement("li");
      row.append(...["address", "bytes", "text"].map((className) => {
        const cell = document.createElement("span");
        cell.className = className;
        return cell;
      }));
      this.#code.append(row);
    }
    state.code.forEach((line, i) => {
      const [address, bytes, text] = this.#code.children[i]!.children as unknown as HTMLElement[];
      setText(address!, hex(line.address, 4));
      setText(bytes!, line.bytes.map((byte) => hex(byte, 2)).join(" "));
      setText(text!, line.text);
    });
  }

  #updateSprites(state: Inspection): void {
    const rows = this.#sprites.rows;
    while (rows.length > state.sprites.length) this.#sprites.deleteRow(-1);
    while (rows.length < state.sprites.length) {
      const row = this.#sprites.insertRow();
      for (let i = 0; i < 7; i++) row.insertCell();
    }
    state.sprites.forEach((sprite, i) => {
      const { palette, flip, layer } = spriteFlags(sprite.attributes);
      // Screen coordinates; OAM stores them offset by (8, 16).
      const cells = [`${sprite.index}`, `${sprite.x - 8}`, `${sprite.y - 16}`, hex(sprite.tile, 2), palette, flip, layer];
      cells.forEach((text, column) => setText(rows[i]!.cells[column]!, text));
    });
    setText(byId("sprite-count"), `${state.sprites.length} of 40`);
  }
}
