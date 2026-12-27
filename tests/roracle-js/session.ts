import {
  benchGroup,
  checkGroup,
  createOracleWasm,
  createSpanRecorder,
  type HostClock,
  nanosecondClock,
  type OracleRequest,
  replayGroup,
} from "../../packages/idealis/src/oracle.js";
import { kinds, recorder, runScenario, scenarios } from "./fixture.js";

/** Runs on Node.js and in the browser. The caller compares the results with the native code. */
export const runSession = async (wasm: BufferSource, host: HostClock) => {
  const { oracle, exchanges } = recorder(await createOracleWasm(wasm));
  const reports: Record<string, unknown> = {};
  for (const scenario of scenarios)
    reports[scenario] = await runScenario(oracle, scenario);

  const checked = await checkGroup(oracle, kinds());
  const replayed = await replayGroup(oracle, kinds(), checked);

  // A large batch grows the Wasm memory; the next output reuses its buffer.
  const batch = (text: string): OracleRequest => ({
    version: 1,
    group: "growth",
    reference: "oracle",
    implementations: ["target"],
    cases: [
      {
        id: "text",
        input: text,
        reference: { kind: "value", value: text },
        actual: [{ kind: "value", value: `${text}!` }],
      },
    ],
  });
  const before = oracle.check(batch("small"));
  const kept = JSON.stringify(before);
  const large = "é".repeat(1 << 20);
  const grown = oracle.check(batch(large));
  oracle.check(batch("other"));
  const stable =
    JSON.stringify(before) === kept && grown.cases[0]?.case.input === large;
  // Too long to send back and to the native binary.
  exchanges.splice(-2, 1);

  const clock = nanosecondClock(host);
  const double = (input: number[]) => ({
    kind: "value" as const,
    value: input.reduce((sum, value) => sum + value * 2, 0),
  });
  const real = await benchGroup(
    oracle,
    {
      group: "real-clock",
      reference: { id: "oracle", run: double },
      implementations: ["left", "right"].map((id) => ({
        id,
        measure: (input: number[], iterations: number) => {
          const spans = createSpanRecorder(clock);
          const buffer = spans.measure("copy", () => Float64Array.from(input));
          const start = clock.now();
          let sum = 0;
          for (let iteration = 0; iteration < iterations; iteration++) {
            sum = 0;
            for (const value of buffer) sum += value * 2;
          }
          return {
            observation: { kind: "value" as const, value: sum },
            elapsed_ns: clock.now() - start,
            iterations,
            checked: "last" as const,
            spans: spans.spans,
          };
        },
      })),
      cases: [{ id: "sum", input: Array.from({ length: 2000 }, (_, i) => i) }],
    },
    { baseline: "left", samples: 3, target_sample_ns: 2_000_000 },
    clock,
  );
  return { reports, checked, replayed, stable, real, exchanges };
};
