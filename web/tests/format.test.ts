import { describe, expect, it } from "vitest";
import { hex, spriteFlags, tileAddress } from "../src/format.ts";

describe("format", () => {
  it("pads hex", () => {
    expect(hex(0xa, 4)).toBe("000A");
  });

  it("describes tiles in each third of the atlas", () => {
    expect(tileAddress(0)).toBe("Tile 0 at $8000, ID $00, sprites");
    expect(tileAddress(128)).toBe("Tile 128 at $8800, ID $80, sprites and background");
    expect(tileAddress(383)).toBe("Tile 383 at $97F0, ID $7F, background");
  });

  it("decodes sprite attributes", () => {
    expect(spriteFlags(0x00)).toEqual({ palette: "OBP0", flip: "none", layer: "front" });
    expect(spriteFlags(0xf0)).toEqual({ palette: "OBP1", flip: "XY", layer: "behind" });
  });
});
