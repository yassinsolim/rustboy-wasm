import { mkdirSync } from "node:fs";
import { type Page, expect, test } from "@playwright/test";

const SHOTS = process.env.SHOT_DIR;
const PREFIX = process.env.SHOT_PREFIX ?? "local";
if (SHOTS) mkdirSync(SHOTS, { recursive: true });

/** OAM slots in Star Breaker and Brick Blitz. */
const SHIP = 0;
const PADDLE = 1;

const problems: string[] = [];

test.beforeEach(async ({ page }) => {
  problems.length = 0;
  page.on("console", (message) => {
    // Software WebGL remarks on the slow canvas read-back that `picture` does.
    if (message.text().includes("GPU stall due to ReadPixels")) return;
    if (message.type() === "error" || message.type() === "warning") problems.push(`console: ${message.text()}`);
  });
  page.on("pageerror", (error) => problems.push(`page: ${error.message}`));
  page.on("requestfailed", (request) => problems.push(`request: ${request.url()}`));
  page.on("response", (response) => {
    if (response.status() >= 400) problems.push(`${response.status()}: ${response.url()}`);
  });
  await page.goto("./");
  await expect(message(page)).toHaveText("Star Breaker is running.");
});

test.afterEach(() => expect(problems).toEqual([]));

const message = (page: Page) => page.locator("#message");
const register = (page: Page, name: string) => page.locator(`[data-register=${name}]`);

/** The picture as the page shows it. */
const picture = (page: Page) => page.locator("#screen").evaluate((c: HTMLCanvasElement) => c.toDataURL());

/** The sprites on screen by OAM index, as the debugger lists them. */
async function sprites(page: Page): Promise<Map<number, { x: number; y: number; tile: string }>> {
  const rows = await page.locator("#sprites").evaluate((body: HTMLTableSectionElement) =>
    [...body.rows].map((row) => [...row.cells].map((cell) => cell.textContent)),
  );
  return new Map(rows.map(([index, x, y, tile]) => [Number(index), { x: Number(x), y: Number(y), tile: tile! }]));
}

/** Column of a sprite; the ship blinks at first, so this waits for it. */
async function spriteX(page: Page, index: number): Promise<number> {
  let x = NaN;
  await expect.poll(async () => (x = (await sprites(page)).get(index)?.x ?? NaN)).not.toBeNaN();
  return x;
}

/** Waits for the title screen, presses Start and waits for the game. */
async function start(page: Page): Promise<void> {
  await expect.poll(async () => (await register(page, "lcdc").innerText()).startsWith("0")).toBe(false);
  await page.waitForTimeout(600);
  const title = await picture(page);
  await page.keyboard.press("Enter");
  await page.waitForTimeout(600);
  expect(await picture(page)).not.toBe(title);
}

async function shot(page: Page, name: string): Promise<void> {
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/${PREFIX}-${name}.png`, fullPage: true });
}

async function hold(page: Page, key: string, milliseconds: number): Promise<void> {
  await page.keyboard.down(key);
  await page.waitForTimeout(milliseconds);
  await page.keyboard.up(key);
}

test("Star Breaker: the ship moves and fires", async ({ page }) => {
  await start(page);
  const from = await spriteX(page, SHIP);
  await hold(page, "ArrowRight", 400);
  expect(await spriteX(page, SHIP)).toBeGreaterThan(from + 10);
  await page.keyboard.down("KeyX");
  await expect.poll(async () => [...(await sprites(page)).values()].some((s) => s.tile === "62")).toBe(true);
  await shot(page, "star-breaker");
  await page.keyboard.up("KeyX");
});

test("Brick Blitz: the paddle moves and the ball flies", async ({ page }) => {
  await page.getByRole("button", { name: /Brick Blitz/ }).click();
  await expect(message(page)).toHaveText("Brick Blitz is running.");
  await start(page);
  const from = await spriteX(page, PADDLE);
  await hold(page, "ArrowLeft", 250);
  expect(await spriteX(page, PADDLE)).toBeLessThan(from - 10);
  const waiting = await picture(page);
  await page.keyboard.press("KeyX");
  await page.waitForTimeout(700);
  expect(await picture(page)).not.toBe(waiting);
  await shot(page, "brick-blitz");
});

test("Sprite Lab: plays notes on the sound channels", async ({ page }) => {
  await page.getByRole("button", { name: /Sprite Lab/ }).click();
  await expect(message(page)).toHaveText("Sprite Lab is running.");
  await page.waitForTimeout(500);
  await page.keyboard.press("Enter");
  await hold(page, "ArrowRight", 100);
  await page.keyboard.down("KeyX");
  const levels = () => page.locator("#meters meter").evaluateAll((all) => all.some((m) => (m as HTMLMeterElement).value > 0));
  await expect.poll(levels).toBe(true);
  await shot(page, "sprite-lab");
  await page.keyboard.up("KeyX");
});

test("debugger pauses and steps one opcode at a time", async ({ page }) => {
  await start(page);
  await page.locator("#debug-run").click();
  await expect(page.locator("#cpu-status")).toContainText("Paused");
  const frozen = await picture(page);
  await page.waitForTimeout(200);
  expect(await picture(page)).toBe(frozen);

  // A frame ends inside VBlank handling or the HALT loop: step until PC moves.
  const seen = new Set([await register(page, "pc").innerText()]);
  for (let i = 0; i < 12; i++) {
    await page.locator("#step-frame").click();
    await page.locator("#step").click();
    const pc = await register(page, "pc").innerText();
    await expect(page.locator("#code li .address").first()).toHaveText(pc);
    seen.add(pc);
    await page.locator("#step").click();
    seen.add(await register(page, "pc").innerText());
  }
  expect(seen.size).toBeGreaterThan(1);

  await page.locator("#atlas").hover({ position: { x: 1, y: 1 } });
  await expect(page.locator("#tile-info")).toContainText("Tile 0 at $8000");
  await shot(page, "debugger");
  await page.locator("#debug-run").click();
  await expect(page.locator("#cpu-status")).toContainText("Running");
});

test("save state brings back an earlier moment", async ({ page }) => {
  await page.locator("#load-state").click();
  await expect(message(page)).toHaveText("There is no saved state for this cartridge yet.");
  await start(page);
  await page.keyboard.press("KeyP");
  const saved = await picture(page);
  const pc = await register(page, "pc").innerText();
  await page.keyboard.press("F5");
  await expect(message(page)).toContainText("State saved");
  await page.keyboard.press("KeyP");
  await hold(page, "ArrowRight", 400);
  await page.keyboard.press("KeyP");
  expect(await picture(page)).not.toBe(saved);
  await page.keyboard.press("F8");
  await expect(message(page)).toHaveText("State loaded.");
  expect(await picture(page)).toBe(saved);
  await expect(register(page, "pc")).toHaveText(pc);

  await page.reload();
  await expect(message(page)).toHaveText("Star Breaker is running.");
  await page.keyboard.press("KeyP");
  await page.keyboard.press("F8");
  await expect(message(page)).toHaveText("State loaded.");
  expect(await picture(page)).toBe(saved);
});

test("palettes, shell and grid change the picture and survive a reload", async ({ page }) => {
  await start(page);
  await page.keyboard.press("KeyP");
  const seen = new Set([await picture(page)]);
  for (const name of ["Pocket greyscale", "Crisp black and white", "Ocean cyan", "Amber phosphor"]) {
    await page.getByRole("button", { name }).click();
    seen.add(await picture(page));
  }
  expect(seen.size).toBe(5);
  await page.getByLabel("Pixel grid").click();
  seen.add(await picture(page));
  expect(seen.size).toBe(6);
  await page.getByRole("button", { name: "Pocket", exact: true }).click();
  await shot(page, "pocket-amber");
  await page.reload();
  await expect(page.getByRole("button", { name: "Amber phosphor" })).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator("#shell")).toHaveAttribute("data-shell", "pocket");
  await expect(page.getByLabel("Pixel grid")).not.toBeChecked();
});

function rom(program: number[]): Buffer {
  const data = Buffer.alloc(0x8000);
  data.set(program, 0x100);
  let sum = 0;
  for (let i = 0x134; i < 0x14d; i++) sum = (sum - data[i]! - 1) & 0xff;
  data[0x14d] = sum;
  return data;
}

test("loads the visitor's own ROM from the file picker and by dropping it", async ({ page }) => {
  await page.locator("#rom-file").setInputFiles({ name: "mine.gb", mimeType: "application/octet-stream", buffer: rom([0x18, 0xfe]) });
  await expect(message(page)).toHaveText("mine.gb is running.");
  await expect(register(page, "pc")).toHaveText("0100");

  const bytes = [...rom([0x00, 0x18, 0xfe])];
  const transfer = await page.evaluateHandle((data) => {
    const files = new DataTransfer();
    files.items.add(new File([new Uint8Array(data)], "dropped.gb"));
    return files;
  }, bytes);
  await page.dispatchEvent("body", "dragover", { dataTransfer: transfer });
  await expect(page.locator("#drop")).toBeVisible();
  await page.dispatchEvent("body", "drop", { dataTransfer: transfer });
  await expect(page.locator("#drop")).toBeHidden();
  await expect(message(page)).toHaveText("dropped.gb is running.");
  await expect(register(page, "pc")).toHaveText("0101");

  await page.locator("#rom-file").setInputFiles({ name: "notes.gb", mimeType: "text/plain", buffer: Buffer.from("hi") });
  await expect(message(page)).toContainText("notes.gb was not loaded: file is too small");
  await expect(register(page, "pc")).toHaveText("0101");
});

test("sound reaches the audio thread and the buffer stays filled", async ({ page }) => {
  await page.evaluate(() => {
    const levels: number[] = [];
    Object.assign(window, { levels });
    const connect = AudioWorkletNode.prototype.connect;
    AudioWorkletNode.prototype.connect = function (this: AudioWorkletNode, ...args: unknown[]) {
      this.port.addEventListener("message", ({ data }) => levels.push(data as number));
      return (connect as (...a: unknown[]) => AudioNode).apply(this, args);
    } as typeof connect;
  });
  await page.keyboard.press("Enter");
  const levels = () => page.evaluate(() => (window as unknown as { levels: number[] }).levels);
  await expect.poll(async () => (await levels()).length, { timeout: 10_000 }).toBeGreaterThan(40);
  expect(Math.max(...(await levels()))).toBeGreaterThan(500);
});

test("Prism Runner runs in Game Boy Color mode and Backspace rewinds gameplay", async ({ page }) => {
  await page.getByRole("button", { name: /Prism Runner/ }).click();
  await expect(message(page)).toHaveText("Prism Runner is running.");
  await expect(page.locator(".bezel-line span")).toHaveText("160×144 · 32,768 colours");
  await page.waitForTimeout(400);
  await page.keyboard.press("Enter");
  await page.waitForTimeout(700);
  const colors = await page.evaluate(() => {
    const c = document.getElementById("screen") as HTMLCanvasElement;
    const g = c.getContext("2d");
    if (!g) return 8;
    const data = g.getImageData(0, 0, c.width, c.height).data;
    const uniq = new Set<number>();
    for (let i = 0; i < data.length; i += 16) {
      uniq.add((data[i]! << 16) | (data[i + 1]! << 8) | data[i + 2]!);
    }
    return uniq.size;
  });
  expect(colors).toBeGreaterThan(4);
  const beforeRewind = await picture(page);
  await page.keyboard.down("Backspace");
  await page.waitForTimeout(450);
  await page.keyboard.up("Backspace");
  expect(await picture(page)).not.toBe(beforeRewind);
  await shot(page, "prism-runner-cgb");
});

test.describe("phone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("plays with the on-screen buttons and never scrolls sideways", async ({ page }) => {
    await expect(page.locator("#debugger")).toBeHidden();
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow).toBeLessThanOrEqual(0);
    await page.waitForTimeout(700);
    await page.getByRole("button", { name: "Start", exact: true }).tap();
    await page.waitForTimeout(500);
    const before = await picture(page);
    const box = (await page.locator("#dpad").boundingBox())!;
    await page.mouse.move(box.x + box.width * 0.88, box.y + box.height / 2);
    await page.mouse.down();
    await expect(page.locator("[data-button=right]")).toHaveClass(/pressed/);
    await page.waitForTimeout(300);
    await page.mouse.up();
    await expect(page.locator("[data-button=right]")).not.toHaveClass(/pressed/);
    expect(await picture(page)).not.toBe(before);
    await shot(page, "phone");
  });
});
