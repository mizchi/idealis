import { mkdir, readFile, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { join } from "node:path";
import { chromium } from "@playwright/test";
import type { TimingBasis } from "../../../packages/idealis/src/oracle.js";
import { bundleModule } from "../../../scripts/bundle-module.js";
import type { run } from "./matmul.js";

const directory = process.argv[2];
if (!directory) throw new Error("usage: run.js OUTPUT_DIRECTORY");
await mkdir(directory, { recursive: true });
const { code } = await bundleModule("evals/experiments/roracle-gpu/matmul.ts");
const wasm = await readFile(
  "crates/roracle/target/wasm32-unknown-unknown/release/roracle.wasm",
);
const server = createServer(({ url }, response) => {
  const [type, body] =
    url === "/entry.js"
      ? ["text/javascript; charset=utf-8", code]
      : url === "/roracle.wasm"
        ? ["application/wasm", wasm]
        : ["text/html", "<!doctype html><title>matmul</title>"];
  response.setHeader("content-type", type);
  // An isolated page gets a finer performance.now().
  response.setHeader("cross-origin-opener-policy", "same-origin");
  response.setHeader("cross-origin-embedder-policy", "require-corp");
  response.end(body);
});
await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
const address = server.address();
if (!address || typeof address === "string")
  throw new Error("Missing server address");
const browser = await chromium.launch({
  channel: "chromium",
  args: ["--enable-unsafe-webgpu", "--enable-webgpu-developer-features"],
});
try {
  const page = await browser.newPage();
  await page.goto(`http://127.0.0.1:${address.port}`);
  const measurements: [string, TimingBasis][] = [
    ["device", { span: "device" }],
    ["total", { span: "total" }],
  ];
  for (const [name, basis] of measurements) {
    const result: Awaited<ReturnType<typeof run>> = await page.evaluate(
      async (basis) => {
        const path = "/entry.js";
        return (await import(path)).run(basis);
      },
      basis,
    );
    if (result.kind === "unavailable")
      throw new Error(
        "This browser has no WebGPU adapter; nothing was measured",
      );
    const file = join(directory, `${name}.json`);
    await writeFile(file, `${JSON.stringify(result.recorded, null, 2)}\n`);
    const { status, failure } = result.recorded.report;
    console.log(file, status, failure ? JSON.stringify(failure.actual) : "");
    if (status !== "matched") process.exitCode = 1;
  }
} finally {
  await browser.close();
  server.close();
}
