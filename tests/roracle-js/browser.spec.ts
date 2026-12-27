import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { test } from "@playwright/test";
import { bundleModule } from "../../scripts/bundle-module.js";
import { assertSession, wasmFile } from "./contract.js";

test("Chromium gives the reports of the native code", async ({ page }) => {
  const { code } = await bundleModule("tests/roracle-js/browser-entry.ts");
  const wasm = await readFile(wasmFile);
  const server = createServer(({ url }, response) => {
    const [type, body] =
      url === "/entry.js"
        ? ["text/javascript; charset=utf-8", code]
        : url === "/roracle.wasm"
          ? ["application/wasm", wasm]
          : ["text/html", "<!doctype html><title>roracle</title>"];
    response.setHeader("content-type", type);
    response.end(body);
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const address = server.address();
  if (!address || typeof address === "string")
    throw new Error("Missing server address");
  try {
    await page.goto(`http://127.0.0.1:${address.port}`);
    const session = await page.evaluate(async () => {
      const path = "/entry.js";
      return (await import(path)).run();
    });
    await assertSession(session);
  } finally {
    await new Promise<void>((resolve, reject) =>
      server.close((error) => (error ? reject(error) : resolve())),
    );
  }
});
