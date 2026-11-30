import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { after, test } from "node:test";
import {
  type Compile,
  nativeFrontend,
} from "../../evals/experiments/nesting-chains/frontends.js";
import {
  bounds,
  checked,
  compileFailure,
  type Input,
  type Outcome,
} from "../../evals/experiments/nesting-chains/outcome.js";
import {
  caseInput,
  kindOf,
  readFixture,
  reproduction,
  type Route,
} from "../../evals/experiments/set-operators/sources.js";
import { startNative } from "../../evals/experiments/usable/native.js";
import type {
  SafetyBounds,
  SafetyProgram,
} from "../../packages/idealis/src/contracts.js";
import { PortableCoreError } from "../../packages/idealis/src/portable-value.js";
import { createPortableWasm } from "../../packages/idealis/src/portable-wasm.js";
import { compileTlaSafety } from "../../packages/idealis/src/tla-safety.js";
import { nativePath, wasmPath } from "../ci/tlc-build.js";

const core = await createPortableWasm(await readFile(wasmPath));
const native = startNative(nativePath);
after(() => native.close());

const guarded = <Value>(
  run: () => Value,
): Value | { kind: "error"; message: string } => {
  try {
    return run();
  } catch (error) {
    assert.ok(error instanceof PortableCoreError);
    return { kind: "error", message: error.message };
  }
};

const wasmCompile: Compile = async (input) => {
  const reply = core.request({
    version: 1,
    request: { kind: "compile-tla", ...input },
  });
  assert.equal(reply.kind, "compiled");
  return reply.program;
};
const typescriptCompile: Compile = async (input) => compileTlaSafety(input);
const nativeRust = nativeFrontend((command) => native.request(command));

interface Path {
  readonly label: string;
  readonly compile: Compile;
  readonly check: (
    program: SafetyProgram,
    limits: SafetyBounds,
  ) => Promise<unknown>;
}

const wasmCheck: Path["check"] = async (program, limits) =>
  guarded(() =>
    core.request({
      version: 1,
      request: { kind: "check-safety", program, bounds: limits },
    }),
  );
const nativeCheck: Path["check"] = (program, limits) =>
  native.request({
    version: 1,
    request: { kind: "check-safety", program, bounds: limits },
  });

const paths: readonly Path[] = [
  {
    label: "TS frontend to Wasm",
    compile: typescriptCompile,
    check: wasmCheck,
  },
  {
    label: "TS frontend to native",
    compile: typescriptCompile,
    check: nativeCheck,
  },
  { label: "Rust frontend Wasm", compile: wasmCompile, check: wasmCheck },
  {
    label: "Rust frontend native",
    compile: nativeRust.compile,
    check: nativeCheck,
  },
];

const route = (path: Path, irVersion: 1 | 2): Route =>
  `${path.label.startsWith("TS") ? "ts" : "rust"}-v${irVersion}`;

const observe = async (path: Path, input: Input): Promise<Outcome> => {
  let program: SafetyProgram;
  try {
    program = await path.compile(input);
  } catch (error) {
    assert.ok(error instanceof Error);
    return compileFailure(error.message);
  }
  return checked(await path.check(program, bounds));
};

const fixture = readFixture();

for (const path of paths)
  for (const irVersion of [1, 2] as const)
    for (const entry of fixture.cases)
      test(`set operators ${entry.name} answers as recorded on ${path.label} v${irVersion}`, async () => {
        assert.deepEqual(
          await observe(path, caseInput(entry.expression, irVersion)),
          entry.observed[route(path, irVersion)],
        );
      });

const stricterThanTlc = ["big_mem_str_vs_tuples"];

test("every recorded response agrees with TLC except the listed stricter one", () => {
  assert.equal(fixture.cases.length, 91);
  assert.deepEqual(
    fixture.cases
      .filter((entry) => kindOf(entry.observed["rust-v2"]) !== entry.tlc.kind)
      .map((entry) => entry.name),
    stricterThanTlc,
  );
});

for (const path of paths)
  for (const irVersion of [1, 2] as const)
    for (const entry of fixture.reproductions)
      test(`set operator reproduction ${entry.name} answers and costs as recorded on ${path.label} v${irVersion}`, async () => {
        const recorded = entry.observed[route(path, irVersion)];
        assert.equal(recorded.stage, "result");
        assert.deepEqual(
          await observe(path, reproduction(entry.name, irVersion)),
          recorded,
        );
      });
