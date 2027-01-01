export function hex(value: number, digits: number): string {
  return value.toString(16).toUpperCase().padStart(digits, "0");
}

/** Describes tile 0-383 by address and by the two ways tile maps refer to it. */
export function tileAddress(tile: number): string {
  const address = `Tile ${tile} at $${hex(0x8000 + tile * 16, 4)}`;
  const id = `ID $${hex(tile & 0xff, 2)}`;
  const users = tile < 128 ? "sprites" : tile < 256 ? "sprites and background" : "background";
  return `${address}, ${id}, ${users}`;
}

export function spriteFlags(attributes: number): { palette: string; flip: string; layer: string } {
  const flip = `${attributes & 0x20 ? "X" : ""}${attributes & 0x40 ? "Y" : ""}`;
  return {
    palette: attributes & 0x10 ? "OBP1" : "OBP0",
    flip: flip || "none",
    layer: attributes & 0x80 ? "behind" : "front",
  };
}
