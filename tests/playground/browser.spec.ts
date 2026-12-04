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
  await expect(status).toHaveText("Module parsed");
  await expect(page.getByText("Counter", { exact: true })).toBeVisible();
  await expect(output).toBeHidden();
  await page.getByText("Raw JSON", { exact: true }).click();
  await expect(output).toBeVisible();
  await expect(output).toContainText('"name": "Counter"');

  await page.getByLabel("Input", { exact: true }).selectOption("config");
  await page.getByRole("button", { name: "Parse" }).click();
  await expect(status).toHaveText("Config parsed");
  await expect(
    page.getByRole("definition").filter({ hasText: /^Init$/ }),
  ).toBeVisible();
  await expect(output).toBeHidden();

  await page.getByLabel("Input", { exact: true }).selectOption("expression");
  await page.getByRole("textbox", { name: "TLA+ source" }).fill("1 = 2 = 3");
  await page.getByRole("button", { name: "Parse" }).click();
  await expect(status).toHaveText("Syntax error");
  await expect(page.getByText(/Line 1, column/)).toBeVisible();

  await page.getByRole("button", { name: "ralloy" }).click();
  await page.getByRole("button", { name: "rtla" }).click();
  await expect(page.getByRole("textbox", { name: "TLA+ source" })).toHaveValue(
    "1 = 2 = 3",
  );
  await page.getByRole("button", { name: "Reset example" }).click();
  await page.getByRole("button", { name: "Parse" }).click();
  await expect(status).toHaveText("Expression parsed");
  await expect(
    page.getByText("Universal quantifier", { exact: true }),
  ).toBeVisible();
});

test("runs TLA+ source and an editable TLC config in the built playground", async ({
  page,
}) => {
  await page.goto(url);
  const run = page.getByRole("button", { name: "Run model" });
  const status = page.getByRole("status");
  await run.click();
  await expect(status).toHaveText("Invariant violated");
  await expect(page.getByText(/BelowThree failed/)).toBeVisible();
  const trace = page.getByRole("table", { name: "Counterexample trace" });
  await expect(trace.getByText("count = 0", { exact: true })).toBeVisible();
  await expect(trace.getByText("count = 3", { exact: true })).toBeVisible();

  await page
    .getByRole("textbox", { name: "TLC config" })
    .fill("INIT Init\nNEXT Next\nINVARIANT Nonnegative");
  await run.click();
  await expect(status).toHaveText("Exploration complete");
  await expect(page.getByText("4", { exact: true })).toBeVisible();

  await page.getByLabel("Max states").fill("1");
  await run.click();
  await expect(status).toHaveText("Exploration limited");
  await expect(page.getByText(/state limit/)).toBeVisible();
});

test("selects and budgets real Alloy commands on a narrow screen", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(url);
  await page.getByRole("button", { name: "ralloy" }).click();
  const analyze = page.getByRole("button", { name: "Analyze" });
  const status = page.getByRole("status");
  await analyze.click();
  await expect(status).toHaveText("Instance found");
  await expect(page.getByText("run FindEdge", { exact: true })).toBeVisible();
  await expect(page.getByRole("table", { name: "Signatures" })).toBeVisible();
  await page.getByRole("link", { name: "View result" }).click();
  await expect(status).toBeInViewport();

  await page.getByLabel("Command index").fill("1");
  await analyze.click();
  await expect(status).toHaveText("Counterexample found");
  await expect(
    page.getByText("check FindCycle", { exact: true }),
  ).toBeVisible();
  await expect(page.getByRole("table", { name: "Relations" })).toContainText(
    "Node$0 → Node$1",
  );

  await page.getByRole("spinbutton", { name: "Work budget" }).fill("0");
  await analyze.click();
  await expect(status).toHaveText("Work limit reached");
  await expect(page.getByRole("table", { name: "Signatures" })).toHaveCount(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(
    390,
  );
});

test("outlines an Alloy model as a dependency graph with lint findings", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(url);
  await page.getByRole("button", { name: "ralloy" }).click();
  await page.getByLabel("Example").selectOption("alloy-outline");
  const status = page.getByRole("status");
  await page.getByRole("button", { name: "Outline" }).click();
  await expect(status).toHaveText("Checks that test nothing");
  const graph = page.getByRole("region", { name: "Dependency graph" });
  await expect(graph).toBeVisible();
  const vacuous = graph.getByRole("button", {
    name: /^command NoBlueWithoutRed/,
  });
  await expect(vacuous).toHaveAccessibleName(/vacuous premise/);
  await expect(page.getByRole("table", { name: "Findings" })).toContainText(
    "vacuous-premise",
  );
  await vacuous.click();
  await expect(vacuous).toHaveAttribute("aria-pressed", "true");
  await expect(
    graph.getByRole("button", { name: /^signature Color/ }),
  ).toHaveClass(/related/);
  await expect(graph.locator("svg path.related").first()).toBeAttached();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(
    390,
  );

  await page.getByLabel("Action").selectOption("analyze");
  await page.getByRole("button", { name: "Analyze" }).click();
  await expect(status).not.toHaveText("Checks that test nothing");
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
  await expect(status).toHaveText("Invariant violated");
});

test("loads learning examples with their inputs, limits and guidance", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(url);
  const examples = page.getByLabel("Example", { exact: true });
  const status = page.getByRole("status");

  await examples.selectOption("tla-liveness");
  await expect(page.getByText(/weak fairness/i)).toBeVisible();
  await expect(page.getByLabel("TLC config", { exact: true })).toHaveValue(
    /PROPERTY EventuallyOne/,
  );
  await page.getByRole("button", { name: "Run model" }).click();
  await expect(status).toHaveText("Liveness violated");
  await expect(page.getByText(/The trace loops back/)).toBeVisible();

  await examples.selectOption("alloy-budget");
  await expect(
    page.getByRole("button", { name: "Alloy ralloy" }),
  ).toHaveAttribute("aria-pressed", "true");
  const budget = page.getByRole("spinbutton", { name: "Work budget" });
  await expect(budget).toHaveValue("0");
  await budget.fill("100000");
  await page.getByRole("button", { name: "Reset example" }).click();
  await expect(budget).toHaveValue("0");
  await page.getByRole("button", { name: "Analyze" }).click();
  await expect(status).toHaveText("Work limit reached");

  await examples.selectOption("parse-diagnostic");
  await expect(page.getByLabel("Input", { exact: true })).toHaveValue(
    "expression",
  );
  await page.getByRole("button", { name: "Parse" }).click();
  await expect(status).toHaveText("Syntax error");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(
    390,
  );
});
