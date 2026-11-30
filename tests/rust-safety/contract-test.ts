import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { TlaError } from "tla-ts";
import { bounds, cases } from "../../evals/experiments/rust-safety/cases.js";
import { assertOracle } from "../../evals/experiments/workspace-oracle/node.js";
import type { TemporalFormula } from "../../packages/idealis/src/contracts.js";
import {
  checkSafety,
  decodeSafetyResult,
} from "../../packages/idealis/src/safety.js";
import { compileTlaSafety } from "../../packages/idealis/src/tla-safety.js";
import {
  checkTlaSource,
  compileTlaSource,
} from "../../packages/idealis/src/tla-source.js";
import { isRecord } from "../../packages/idealis/src/trace.js";
import { nativePath } from "../ci/tlc-build.js";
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

test("weak fairness uses the component labels within the work budget", async () => {
  const source = await readFile(
    "fixtures/streett-fairness/FairCounters.tla",
    "utf8",
  );
  const wasm = await createCiWasm();
  for (const [irVersion, maxWork] of [
    [1, 1_600_000],
    [2, 2_100_000],
  ] as const) {
    const result = checkTlaSource(
      wasm,
      {
        source,
        config:
          "CONSTANTS Width = 6 StrongCount = 0\nSPECIFICATION Spec\nPROPERTY FirstReturns\nCHECK_DEADLOCK FALSE",
        irVersion,
      },
      { ...bounds, maxStates: 10000, maxTemporalNodes: 20000, maxWork },
    );
    assert.equal(result.status, "complete");
    assert.equal(result.states, 4096);
    assert.equal(result.generated, 24577);
  }
});

test("strong fairness fits in a property-sized temporal product in native and Wasm", async () => {
  const source = await readFile(
    "fixtures/streett-fairness/FairCounters.tla",
    "utf8",
  );
  const config =
    "CONSTANTS Width = 4 StrongCount = 4\nSPECIFICATION Spec\nPROPERTIES FirstReturns\nCHECK_DEADLOCK FALSE";
  const wasm = await createCiWasm();
  const native = startCiNative();
  try {
    for (const irVersion of [1, 2] as const) {
      for (const [maxTemporalNodes, maxWork, status, reason] of [
        [1024, 1_000_000, "complete", null],
        [1, 1_000_000, "bounded", "temporal"],
        [1024, 1, "bounded", "work"],
      ] as const) {
        const input = { source, config, irVersion };
        const limit = { ...bounds, maxStates: 1024, maxTemporalNodes, maxWork };
        const result = await native.request({
          version: 1,
          request: { kind: "check-tla", ...input, bounds: limit },
        });
        assert.ok(
          isRecord(result) && result.kind === "safety",
          JSON.stringify(result),
        );
        const checked = decodeSafetyResult(result.result);
        assert.equal(
          checked.status,
          status,
          `IR v${irVersion} with ${maxTemporalNodes} product nodes`,
        );
        assert.equal(checked.reason, reason);
        if (status === "complete") {
          assert.equal(checked.states, 256);
          assert.equal(checked.generated, 1025);
        }
        assert.deepEqual(checkTlaSource(wasm, input, limit), checked);
      }
    }
  } finally {
    await native.close();
  }
});

test("strong fairness uses all 64 label bits and can force the native tableau", () => {
  const source = String.raw`---- MODULE FairMask ----
EXTENDS Integers
CONSTANT Count
VARIABLE x
Init == x = 0
Next == x' = 1 - x
Good == x = 0 /\ Next
Spec == Init /\ [][Next]_x /\ (\A i \in 1..Count : SF_x(Good))
VisitsOne == []<>(x = 1)
====`;
  for (const irVersion of [1, 2] as const) {
    for (const [count, tableau, status] of [
      [4, "0", "complete"],
      [4, "1", "bounded"],
      [32, "0", "complete"],
      [33, "0", "bounded"],
    ] as const) {
      const request = {
        kind: "check-tla",
        source,
        config: `CONSTANT Count = ${count}\nSPECIFICATION Spec\nPROPERTIES VisitsOne\nCHECK_DEADLOCK FALSE`,
        irVersion,
        bounds: { ...bounds, maxTemporalNodes: 8, maxWork: 20_000 },
      };
      const response: unknown = JSON.parse(
        execFileSync(nativePath, [], {
          input: `${JSON.stringify({ version: 1, request })}\n`,
          encoding: "utf8",
          env: { ...process.env, RTLC_FAIRNESS_TABLEAU: tableau },
        }),
      );
      assert.ok(
        isRecord(response) && response.kind === "safety",
        JSON.stringify(response),
      );
      const checked = decodeSafetyResult(response.result);
      assert.equal(
        checked.status,
        status,
        `v${irVersion}, ${count} pairs, tableau=${tableau}`,
      );
      assert.equal(checked.states, 2);
    }
  }
});

test("a speculative fairness depth limit retries only within the remaining work", async () => {
  const source = String.raw`---- MODULE FairDepth ----
EXTENDS Integers
VARIABLE x
RECURSIVE R(_)
R(n) == IF n = 0 THEN x = 0 ELSE R(n - 1)
Init == x = 0
Next == x' = x
Spec == Init /\ [][Next]_x /\ SF_x(Next)
Prop == <>(x = 1)
Deep == []<>R(200)
====`;
  const wasm = await createCiWasm();
  const program = compileTlaSource(wasm, {
    source,
    config: "SPECIFICATION Spec\nPROPERTIES Prop Deep\nCHECK_DEADLOCK FALSE",
    irVersion: 2,
  });
  assert.equal(program.version, 2);
  const [property, deep] = program.properties ?? [];
  assert.ok(property && deep && program.fairness);
  const atom = (value: boolean): TemporalFormula<2> => ({
    kind: "atom",
    expression: { op: "literal", value: { type: "bool", value } },
  });
  const native = startCiNative();
  try {
    for (const [evaluateDeep, maxWork, status, reason] of [
      [false, 100_000, "liveness-violation", null],
      [true, 100_000, "bounded", "evaluation"],
      [false, 100, "bounded", "work"],
    ] as const) {
      const input = {
        ...program,
        properties: [property],
        fairness: [
          ...program.fairness,
          {
            kind: "or",
            left: atom(true),
            right: {
              kind: "and",
              left: atom(evaluateDeep),
              right: deep.formula,
            },
          } as const,
        ],
      };
      const limit = { ...bounds, maxWork };
      const result = checkSafety(wasm, input, limit);
      assert.equal(result.status, status);
      assert.equal(result.reason, reason);
      if (status === "liveness-violation") {
        const violation = result.violation;
        assert.ok(violation && violation.loopStart !== undefined);
        assert.deepEqual(
          violation.trace[violation.loopStart]?.values,
          violation.trace.at(-1)?.values,
        );
      }
      const response = await native.request({
        version: 1,
        request: { kind: "check-safety", program: input, bounds: limit },
      });
      assert.deepEqual(response, { kind: "safety", result });
    }
  } finally {
    await native.close();
  }
});

test("strong fairness refines components and returns a replayable fair lasso", async () => {
  const source = await readFile(
    "fixtures/streett-fairness/Guarded.tla",
    "utf8",
  );
  const wasm = await createCiWasm();
  for (const irVersion of [1, 2] as const) {
    for (const spec of [
      "Strong",
      "Weak",
      "Refine",
      "Witness",
      "Quantified",
    ] as const) {
      const result = checkTlaSource(
        wasm,
        {
          source,
          config: `SPECIFICATION ${spec}\nPROPERTIES ReachesTwo\nCHECK_DEADLOCK FALSE`,
          irVersion,
        },
        bounds,
      );
      assert.equal(result.states, 3, spec);
      assert.equal(result.generated, 4, spec);
      if (spec === "Strong" || spec === "Quantified") {
        assert.equal(result.status, "complete", spec);
        continue;
      }

      assert.equal(result.status, "liveness-violation", spec);
      const violation = result.violation;
      assert.ok(violation && violation.loopStart !== undefined, spec);
      assert.equal(violation.name, "ReachesTwo");
      const states = violation.trace.map(({ values }) => {
        const value = values[0];
        assert.ok(value?.type === "int", spec);
        return Number(value.value);
      });
      assert.equal(states[0], 0, spec);
      assert.ok(
        states.every((x) => x !== 2),
        spec,
      );
      const edges = states.map((from, index) => {
        const to = states[index + 1] ?? states[violation.loopStart!];
        const action =
          index + 1 < states.length
            ? violation.trace[index + 1]?.action
            : violation.loopAction;
        if (from === to) {
          assert.equal(action, "<stuttering>", spec);
        } else {
          assert.equal(action, from === 0 ? "Enter" : "Back", spec);
          assert.equal(to, 1 - from, spec);
        }
        return { from, to };
      });
      const loop = edges.slice(violation.loopStart);
      assert.ok(loop.length > 0, spec);
      const enters = loop.some(({ from, to }) => from === 0 && to === 1);
      const goesBack = loop.some(({ from, to }) => from === 1 && to === 0);
      if (spec === "Weak") {
        // Enter and Escape are each disabled on some loop edge, or taken.
        assert.ok(enters || loop.some(({ from }) => from !== 0), spec);
        assert.ok(
          loop.some(({ from }) => from !== 1),
          spec,
        );
      } else if (spec === "Refine") {
        // Escape is never taken, so it must be disabled on every loop edge.
        assert.ok(
          loop.every(({ from }) => from === 0),
          spec,
        );
      } else {
        assert.ok(enters && goesBack, spec);
      }
    }
  }
});

test("Streett refinement rechecks a second pair after the first cut", async () => {
  const source = await readFile(
    "fixtures/streett-fairness/Guarded.tla",
    "utf8",
  );
  const wasm = await createCiWasm();
  for (const irVersion of [1, 2] as const) {
    const result = checkTlaSource(
      wasm,
      {
        source,
        config:
          "SPECIFICATION Cascade\nPROPERTIES ReachesThree\nCHECK_DEADLOCK FALSE",
        irVersion,
      },
      bounds,
    );
    assert.equal(result.status, "complete");
    assert.equal(result.states, 4);
    assert.equal(result.generated, 6);
  }
});

test("unclassified fairness uses the tableau and an invalid action remains an error", async () => {
  const source = await readFile(
    "fixtures/streett-fairness/Guarded.tla",
    "utf8",
  );
  const wasm = await createCiWasm();
  for (const irVersion of [1, 2] as const) {
    const input = {
      source,
      config:
        "SPECIFICATION Alternative\nPROPERTIES ReachesTwo\nCHECK_DEADLOCK FALSE",
      irVersion,
    };
    assert.equal(
      checkTlaSource(wasm, input, bounds).status,
      "liveness-violation",
    );
    for (const [spec, property] of [
      ["Invalid", "ReachesTwo"],
      ["Invalid", "StartsAtZero"],
      ["InvalidConditional", "ReachesTwo"],
    ]) {
      assert.throws(
        () =>
          checkTlaSource(
            wasm,
            {
              ...input,
              config: `SPECIFICATION ${spec}\nPROPERTIES ${property}\nCHECK_DEADLOCK FALSE`,
            },
            bounds,
          ),
        /division by zero/i,
      );
    }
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
