export interface Palette {
  id: string;
  name: string;
  /** Lightest shade first, 0xRRGGBB. */
  shades: [number, number, number, number];
}

export const PALETTES: readonly Palette[] = [
  { id: "dmg", name: "DMG olive green", shades: [0x9bbc0f, 0x8bac0f, 0x306230, 0x0f380f] },
  { id: "pocket", name: "Pocket greyscale", shades: [0xc8cbbb, 0x8f9486, 0x50554c, 0x1b1d1a] },
  { id: "amber", name: "Amber phosphor", shades: [0xffbf47, 0xcf8420, 0x77440b, 0x241203] },
  { id: "ocean", name: "Ocean cyan", shades: [0xd3f3f0, 0x6cc0cc, 0x27658c, 0x0b1c3b] },
  { id: "mono", name: "Crisp black and white", shades: [0xffffff, 0xaaaaaa, 0x555555, 0x000000] },
];

export function findPalette(id: string): Palette {
  return PALETTES.find((palette) => palette.id === id) ?? PALETTES[0]!;
}

export function cssColor(rgb: number): string {
  return `#${rgb.toString(16).padStart(6, "0")}`;
}
