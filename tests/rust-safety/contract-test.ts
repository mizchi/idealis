import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { TlaError } from "tla-ts";
import { bounds, cases } from "../../evals/experiments/rust-safety/cases.js";
import { assertOracle } from "../../evals/experiments/workspace-oracle/node.js";
import {
  checkSafety,
  decodeSafetyResult,
} from "../../packages/idealis/src/safety.js";
import { compileTlaSafety } from "../../packages/idealis/src/tla-safety.js";
import { checkTlaSource } from "../../packages/idealis/src/tla-source.js";
import { isRecord } from "../../packages/idealis/src/trace.js";
import {
  startCiNative,
  createCiWasm,
  checkCiReference,
} from "../ci/tlc-checkers.js";

test("Rust generates TLA states and checks safety in native and Wasm without a materialized graph", async () => {
  const core = await createCiWasm();
  const native = startCiNative();
  try {
    for (const entry of cases) {
      const program = compileTlaSafety(entry);
      const limit = entry.bounds ?? bounds;
      const actual = await native.request({
        version: 1,
        request: { kind: "check-safety", program, bounds: limit },
      });
      assert.ok(isRecord(actual));
      if (entry.expected === "error") {
        assert.equal(actual.kind, "error", entry.name);
        assert.throws(
          () => checkSafety(core, program, limit),
          { name: "PortableCoreError" },
          entry.name,
        );
      } else {
        assert.equal(
          actual.kind,
          "safety",
          `${entry.name}: ${JSON.stringify(actual)}`,
        );
        const result = decodeSafetyResult(actual.result);
        assertOracle(checkSafety(core, program, limit), result, entry.name);
        assert.equal(result.status, entry.expected, entry.name);
      }
      if (entry.bounds || entry.name === "empty") continue;
      const reference = await checkCiReference(entry).catch(
        (error: unknown) => {
          if (entry.expected !== "error") throw error;
          assert.ok(error instanceof TlaError);
          return undefined;
        },
      );
      if (!reference) continue;
      assert.equal(
        reference.status,
        entry.expected === "complete" ? "success" : entry.expected,
        `${entry.name}: ${JSON.stringify(reference)}`,
      );
      if (entry.expected !== "error" && actual.kind === "safety") {
        const result = decodeSafetyResult(actual.result);
        assert.equal(result.states, reference.distinctStates, entry.name);
        assert.equal(result.generated, reference.generatedStates, entry.name);
        if (result.violation && reference.violation) {
          assertOracle(
            result.violation.trace.map((step) =>
              Object.fromEntries(
                program.variables.map((name, index) => {
                  const value = step.values[index];
                  assert.ok(
                    value && (value.type === "int" || value.type === "bool"),
                  );
                  return [
                    name,
                    value.type === "bool"
                      ? value.value
                      : Number(value.type === "int" ? value.value : NaN),
                  ];
                }),
              ),
            ),
            reference.violation.trace.map((step) => step.state),
            entry.name,
          );
        }
      }
    }
  } finally {
    await native.close();
  }
});

const bindingDomainCases = [
  {
    name: "set map in an action operator",
    source: String.raw`---- MODULE M ----
EXTENDS Integers
VARIABLE r
Init == r = {}
A(p) == r' = {<<x, y>> : x \in {1, 2}, y \in {t \in {1, 2} : t = p}}
Next == \E p \in {1} : A(p)
Inv == r = {} \/ r = {<<1, 1>>, <<2, 1>>}
====`,
    states: 2,
  },
  {
    name: "quantifiers over a state-dependent comprehension",
    source: String.raw`---- MODULE M ----
EXTENDS Integers
VARIABLE n
Init == n = 2
Next == n' = n
S == {<<x, x>> : x \in 1..n}
Inv == /\ \A a \in S, b \in S : a[1] = a[2] /\ b[1] = b[2]
       /\ \E a \in S, b \in S : a[1] = 1 /\ b[1] = 2
====`,
    states: 1,
  },
];

for (const { name, source, states } of bindingDomainCases) {
  for (const irVersion of [1, 2] as const) {
    test(`later binding domains reserve earlier slots: ${name} (IR v${irVersion})`, async () => {
      const core = await createCiWasm();
      const input = {
        source,
        config: "INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE",
        irVersion,
      };
      const rust = checkTlaSource(core, input, bounds);
      assert.equal(rust.status, "complete");
      assert.equal(rust.states, states);
      const typescript = checkSafety(core, compileTlaSafety(input), bounds);
      assert.equal(typescript.status, "complete");
      assert.equal(typescript.states, states);
    });
  }
}

test("reuses temporal atom evaluation for nested Next and composed fairness", async () => {
  const directory = "fixtures/temporal-atom-cache";
  const source = await readFile(`${directory}/ComposedFairness.tla`, "utf8");
  const native = startCiNative();
  try {
    for (const [property, status] of [
      ["FirstReturns", "complete"],
      ["LastReturns", "liveness-violation"],
    ] as const) {
      const config = await readFile(
        `${directory}/Composed-${property}.cfg`,
        "utf8",
      );
      for (const irVersion of [1, 2] as const) {
        const result = await native.request({
          version: 1,
          request: {
            kind: "check-tla",
            source,
            config,
            irVersion,
            bounds: {
              maxDepth: 100,
              maxStates: 2000,
              maxTemporalNodes: 10000,
              maxWork: 45000,
            },
          },
        });
        assert.ok(
          isRecord(result) && result.kind === "safety",
          JSON.stringify(result),
        );
        const checked = decodeSafetyResult(result.result);
        assert.equal(checked.status, status, `IR v${irVersion} ${property}`);
        assert.equal(checked.states, 256);
        assert.equal(checked.generated, 1025);
        assert.ok(checked.work <= 45000);
        if (status === "liveness-violation") {
          assert.equal(checked.violation?.name, property);
          assert.ok(checked.violation?.loopStart !== undefined);
        }
      }
    }
  } finally {
    await native.close();
  }
});

test("the unmodified upstream DieHard model finds the same shortest solution", async () => {
  const source = await readFile("fixtures/die-hard/DieHard.tla", "utf8");
  const core = await createCiWasm();
  for (const invariants of ["TypeOK", "TypeOK NotSolved"]) {
    const options = {
      source,
      config: `INIT Init\nNEXT Next\nINVARIANT ${invariants}`,
    };
    const actual = checkSafety(core, compileTlaSafety(options), bounds);
    const reference = await checkCiReference(options);
    assert.equal(
      actual.status,
      reference.status === "success" ? "complete" : reference.status,
    );
    assert.equal(actual.states, reference.distinctStates);
    assert.equal(actual.generated, reference.generatedStates);
    if (actual.violation) {
      assert.equal(actual.violation.trace.length, 7);
      assertOracle(
        actual.violation.trace.map((step) =>
          step.values.map((value) =>
            Number(value.type === "int" ? value.value : NaN),
          ),
        ),
        reference.violation?.trace.map((step) => [
          step.state.big,
          step.state.small,
        ]),
      );
    }
  }
});
