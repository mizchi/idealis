import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { compileTlaSafety } from "../../../packages/idealis/src/tla-safety.js";
import { nativeFrontend } from "../nesting-chains/frontends.js";
import {
  bounds,
  checked,
  compileFailure,
  type Input,
  type Outcome,
} from "../nesting-chains/outcome.js";
import { startNative } from "../usable/native.js";
import {
  caseInput,
  type Case,
  type Fixture,
  fixturePath,
  type Observed,
  reproduction,
  reproductionInvariants,
  type Reproduction,
  type Route,
  routes,
  type TlcResponse,
} from "./sources.js";

const [binary, java, jar] = process.argv.slice(2);
assert.ok(binary, "usage: record <native binary> [<java> <tla2tools.jar>]");

const native = startNative(binary);
const rust = nativeFrontend((command) => native.request(command));

const observe = async (route: Route, input: Input): Promise<Outcome> => {
  try {
    const program = route.startsWith("ts")
      ? compileTlaSafety(input)
      : await rust.compile(input);
    return checked(
      await native.request({
        version: 1,
        request: { kind: "check-safety", program, bounds },
      }),
    );
  } catch (error) {
    return compileFailure(
      error instanceof Error ? error.message : String(error),
    );
  }
};

const observeAll = async (
  input: (version: 1 | 2) => Input,
): Promise<Observed> => {
  const entries = await Promise.all(
    routes.map(async (route) => [
      route,
      await observe(route, input(route.endsWith("v1") ? 1 : 2)),
    ]),
  );
  return Object.fromEntries(entries) as Observed;
};

const tlc = (expression: string): TlcResponse => {
  assert.ok(java && jar);
  const directory = mkdtempSync(join(tmpdir(), "set-operators-"));
  const input = caseInput(expression, 2);
  writeFileSync(join(directory, "SetOperators.tla"), input.source);
  writeFileSync(
    join(directory, "SetOperators.cfg"),
    input.config.replace("\nCHECK_DEADLOCK FALSE", ""),
  );
  const run = spawnSync(
    java,
    [
      "-XX:+UseSerialGC",
      "-cp",
      jar,
      "tlc2.TLC",
      "-deadlock",
      "-workers",
      "1",
      "-metadir",
      join(directory, "states"),
      "SetOperators.tla",
    ],
    { cwd: directory, encoding: "utf8" },
  );
  assert.equal(run.error, undefined);
  const text = run.stdout + run.stderr;
  if (text.includes("Model checking completed. No error has been found"))
    return { kind: "true" };
  if (
    text.includes("Invariant Inv is violated") ||
    text.includes("The invariant of Inv is equal to FALSE")
  )
    return { kind: "false" };
  const message = /^Error: (.*)$/m.exec(text)?.[1];
  assert.ok(message, text.slice(-400));
  return { kind: "error", message };
};

const fixture: Fixture = JSON.parse(readFileSync(fixturePath, "utf8"));
const cases: Case[] = [];
for (const entry of fixture.cases)
  cases.push({
    name: entry.name,
    expression: entry.expression,
    tlc: java && jar ? tlc(entry.expression) : entry.tlc,
    observed: await observeAll((version) =>
      caseInput(entry.expression, version),
    ),
  });
const reproductions: Reproduction[] = [];
for (const name of Object.keys(
  reproductionInvariants,
) as (keyof typeof reproductionInvariants)[])
  reproductions.push({
    name,
    observed: await observeAll((version) => reproduction(name, version)),
  });
native.close();
writeFileSync(
  fixturePath,
  JSON.stringify({ cases, reproductions }, null, 1) + "\n",
);
