/** Record the frames and positions of the WebGPU build of Tidegate, from a blood_libs checkout. */
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { basename, extname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { chromium } from "@playwright/test";

type Frame = {
  x: number;
  y: number;
  z: number;
  collected: number;
  won: boolean;
};
type Simulation = {
  LEFT: number;
  RIGHT: number;
  FORWARD: number;
  openGame(
    wasm: Uint8Array,
    glb: Uint8Array,
  ): Promise<{ frame(mask: number, ticks: number): Frame }>;
};
declare global {
  interface Window {
    advance(ticks: number): void;
  }
}

const renderers = {
  swiftshader: [
    "--enable-unsafe-webgpu",
    "--enable-unsafe-swiftshader",
    "--enable-features=Vulkan",
    "--use-vulkan=swiftshader",
    "--use-angle=swiftshader",
  ],
  metal: ["--enable-unsafe-webgpu", "--use-angle=metal"],
};
const types: Record<string, string> = {
  ".html": "text/html",
  ".js": "text/javascript",
  ".css": "text/css",
  ".wasm": "application/wasm",
};
// The same inputs as engine/replay.blood.
const plan = [
  ["a", "LEFT", 24],
  ["w", "FORWARD", 24],
  ["d", "RIGHT", 48],
  ["w", "FORWARD", 25],
  ["a", "LEFT", 24],
  ["w", "FORWARD", 105],
] as const;

const [checkout, output] = process.argv.slice(2);
if (!checkout || !output)
  throw new Error("usage: capture.ts BLOOD_LIBS OUTPUT_DIR");
const root = resolve(checkout);
const site = join(root, "dist/tidegate");
await mkdir(output, { recursive: true });

const simulation = (await import(
  pathToFileURL(join(root, "engine/web/simulation.js")).href
)) as Simulation;
const { frame } = await simulation.openGame(
  await readFile(join(site, "game.wasm")),
  await readFile(join(site, "tidegate.glb")),
);
const bits = (value: number) =>
  new BigUint64Array(new Float64Array([value]).buffer)[0];
const line = ({ x, y, z, collected, won }: Frame) =>
  `${bits(x)} ${bits(y)} ${bits(z)} ${collected} ${Number(won)}\n`;
let trace = line(frame(0, 0));
for (const [, action, ticks] of plan)
  for (let tick = 0; tick < ticks; tick++)
    trace += line(frame(simulation[action], 1));
await writeFile(join(output, "wasm.trace"), trace);

const server = createServer((request, response) => {
  const name =
    basename(new URL(request.url ?? "/", "http://localhost").pathname) ||
    "index.html";
  readFile(join(site, name)).then(
    (body) =>
      response
        .writeHead(200, {
          "content-type": types[extname(name)] ?? "application/octet-stream",
        })
        .end(body),
    () => response.writeHead(name === "favicon.ico" ? 204 : 404).end(),
  );
});
await new Promise<void>((ready) => server.listen(0, "127.0.0.1", ready));
const url = `http://127.0.0.1:${(server.address() as AddressInfo).port}/`;

try {
  for (const [name, args] of Object.entries(renderers)) {
    const browser = await chromium.launch({ channel: "chromium", args });
    try {
      for (const tick of [0, 95, 120]) {
        const page = await browser.newPage({
          viewport: { width: 960, height: 540 },
        });
        const errors: string[] = [];
        page.on("pageerror", (error) => errors.push(error.message));
        page.on("console", (message) => {
          if (message.type() === "error") errors.push(message.text());
        });
        await page.addInitScript(() => {
          let queue: FrameRequestCallback[] = [];
          let time: number | undefined;
          window.requestAnimationFrame = (callback) => queue.push(callback);
          window.advance = (ticks) => {
            time ??= performance.now();
            while (ticks > 0) {
              const step = Math.min(ticks, 5);
              time += (step * 1000) / 60 + 0.0001;
              const callbacks = queue;
              queue = [];
              for (const callback of callbacks) callback(time);
              ticks -= step;
            }
          };
        });
        await page.goto(url);
        await page.waitForSelector('#game[data-mode="play"]', {
          state: "attached",
        });
        let left = tick;
        for (const [key, , ticks] of plan) {
          const step = Math.min(ticks, left);
          if (step === 0) break;
          await page.keyboard.down(key);
          await page.evaluate((count) => window.advance(count), step);
          await page.keyboard.up(key);
          left -= step;
        }
        // The page draws between the last two ticks, but `--shot` draws the last one.
        if (tick > 0) await page.evaluate(() => window.advance(0.999));
        const adapter = await page.evaluate(async () => {
          const info = (await navigator.gpu.requestAdapter())?.info;
          return info && `${info.vendor} ${info.architecture}`;
        });
        await page.screenshot({ path: join(output, `${name}-${tick}.png`) });
        if (errors.length > 0)
          throw new Error(`${name} ${tick}: ${errors.join("; ")}`);
        console.log(name, tick, browser.version(), adapter);
        await page.close();
      }
    } finally {
      await browser.close();
    }
  }
} finally {
  server.close();
}
