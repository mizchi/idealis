import assert from "node:assert/strict";
import { readFile, readdir } from "node:fs/promises";
import { createServer } from "node:http";
import { extname } from "node:path";
import { expect, test } from "@playwright/test";

const built = "tools/idealis-playground/dist";
const contentTypes: Readonly<Record<string, string>> = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript",
  ".css": "text/css",
  ".wasm": "application/wasm",
};
const assets = new Map([["/playground/", "index.html"]]);
const server = createServer(async (request, response) => {
  const path = new URL(request.url ?? "/", "http://localhost").pathname;
  const file = assets.get(path);
  if (!file) {
    response.writeHead(404).end();
    return;
  }
  try {
    const body = await readFile(`${built}/${file}`);
    response
      .writeHead(200, {
        "Content-Type":
          contentTypes[extname(file)] ?? "application/octet-stream",
      })
      .end(body);
  } catch {
    response.writeHead(500).end();
  }
});

let url: string;
test.beforeAll(async () => {
  for (const asset of await readdir(`${built}/assets`))
    assets.set(`/playground/assets/${asset}`, `assets/${asset}`);
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const address = server.address();
  assert.ok(address && typeof address !== "string");
  url = `http://127.0.0.1:${address.port}/playground/`;
});

test.afterAll(async () => {
  if (!server.listening) return;
  await new Promise<void>((resolve, reject) =>
    server.close((error) => (error ? reject(error) : resolve())),
  );
});

test("parses and edits rtla inputs from the built playground", async ({
  page,
}) => {
  await page.goto(url);
  await page.getByLabel("Input", { exact: true }).selectOption("module");
  const status = page.getByRole("status");
  const output = page.getByLabel("JSON result");
  await page.getByRole("button", { name: "Parse" }).click();
  await expect(status).toHaveText("parsed");
  await expect(output).toContainText('"name": "Counter"');

  await page.getByLabel("Input", { exact: true }).selectOption("config");
  await page.getByRole("button", { name: "Parse" }).click();
  await expect(status).toHaveText("parsed");
  await expect(output).toContainText('"init": "Init"');

  await page.getByLabel("Input", { exact: true }).selectOption("expression");
  await page.getByRole("textbox", { name: "TLA+ source" }).fill("1 = 2 = 3");
  await page.getByRole("button", { name: "Parse" }).click();
  await expect(status).toHaveText("syntax");
  await expect(output).toContainText('"line": 1');

  await page.getByRole("button", { name: "ralloy" }).click();
  await page.getByRole("button", { name: "rtla" }).click();
  await expect(page.getByRole("textbox", { name: "TLA+ source" })).toHaveValue(
    "1 = 2 = 3",
  );
  await page.getByRole("button", { name: "Reset example" }).click();
  await page.getByRole("button", { name: "Parse" }).click();
  await expect(status).toHaveText("parsed");
  await expect(output).toContainText('"kind": "Forall"');
});

test("runs TLA+ source and an editable TLC config in the built playground", async ({
  page,
}) => {
  await page.goto(url);
  const run = page.getByRole("button", { name: "Run model" });
  const status = page.getByRole("status");
  const output = page.getByLabel("JSON result");
  await run.click();
  await expect(status).toHaveText("invariant-violation");
  await expect(output).toContainText('"name": "BelowThree"');
  await expect(output).toContainText('"value": "3"');

  await page
    .getByRole("textbox", { name: "TLC config" })
    .fill("INIT Init\nNEXT Next\nINVARIANT Nonnegative");
  await run.click();
  await expect(status).toHaveText("complete");
  await expect(output).toContainText('"states": 4');

  await page.getByLabel("Max states").fill("1");
  await run.click();
  await expect(status).toHaveText("bounded");
  await expect(output).toContainText('"reason": "states"');
});

test("selects and budgets real Alloy commands on a narrow screen", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(url);
  await page.getByRole("button", { name: "ralloy" }).click();
  const analyze = page.getByRole("button", { name: "Analyze" });
  const status = page.getByRole("status");
  const output = page.getByLabel("JSON result");

  await analyze.click();
  await expect(status).toHaveText("instance");
  await expect(output).toContainText('"label": "FindEdge"');
  await page.getByRole("link", { name: "View result" }).click();
  await expect(status).toBeInViewport();

  await page.getByLabel("Command index").fill("1");
  await analyze.click();
  await expect(status).toHaveText("counterexample");
  await expect(output).toContainText('"label": "FindCycle"');

  await page.getByRole("spinbutton", { name: "Work budget" }).fill("0");
  await analyze.click();
  await expect(status).toHaveText("unknown");
  await expect(output).toContainText('"instance": null');
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(
    390,
  );
});

test("stops a pending run and accepts another request", async ({ page }) => {
  await page.goto(url);
  const binary = "**/assets/idealis_core-*.wasm";
  await page.route(binary, () => undefined);
  const requested = page.waitForRequest(binary);
  const run = page.getByRole("button", { name: "Run model" });
  const status = page.getByRole("status");

  await run.click();
  await requested;
  await expect(status).toHaveText("Running…");
  await page.getByRole("button", { name: "Stop" }).click();
  await expect(status).toHaveText("Stopped");
  await page.unroute(binary);

  await run.click();
  await expect(status).toHaveText("invariant-violation");
});
