import {
  benchGroup,
  type HostOracleGroup,
  type JsonValue,
  type NanosecondClock,
  type Oracle,
  type OracleBenchReport,
  type OracleRequest,
} from "../../packages/idealis/src/oracle.js";

export type Scenario =
  | "matched"
  | "mismatch"
  | "zero"
  | "backwards"
  | "budget"
  | "missing-span";

export const scenarios: readonly Scenario[] = [
  "matched",
  "mismatch",
  "zero",
  "backwards",
  "budget",
  "missing-span",
];

/** The same group as crates/roracle/tests/host_parity.rs, on a clock that only the code moves. */
export const runScenario = (
  oracle: Oracle,
  scenario: Scenario,
): Promise<OracleBenchReport> => {
  let now = 0;
  let calls = 0;
  const clock: NanosecondClock = {
    name: "host",
    now: () => (scenario === "backwards" && calls > 6 ? now-- : now++),
  };
  const target = (id: string, cost: number) => ({
    id,
    measure: (input: number, iterations: number) => {
      calls++;
      const start = now;
      now += 5;
      const kernel = now;
      now += scenario === "zero" ? 0 : cost * input * iterations;
      const end = now;
      now += 3;
      const wrong = scenario === "mismatch" && id === "fast" && calls > 14;
      return {
        observation: {
          kind: "value" as const,
          value: [wrong ? -1 : input * 0.5, "é"],
        },
        elapsed_ns: end - kernel,
        iterations,
        checked: "last" as const,
        spans: [
          { name: "copy", clock: "host", start_ns: start, end_ns: kernel },
          ...(scenario === "missing-span" && id === "fast"
            ? []
            : [
                {
                  name: "kernel",
                  clock: "host",
                  start_ns: kernel,
                  end_ns: end,
                },
              ]),
          { name: "total", clock: "host", start_ns: start, end_ns: now },
        ],
      };
    },
  });
  const workload = (size: number) => ({
    size,
    size_unit: "element",
    amount: size,
    amount_unit: "element",
  });
  return benchGroup(
    oracle,
    {
      group: "host-parity",
      reference: {
        id: "oracle",
        run: (input: number) => ({ kind: "value", value: [input * 0.5, "é"] }),
      },
      implementations: [target("slow", 100), target("fast", 40)],
      cases: [
        { id: "one", input: 1, workload: workload(1) },
        { id: "three", input: 3, workload: workload(3) },
      ],
    },
    {
      baseline: "slow",
      basis: scenario === "missing-span" ? { span: "kernel" } : "kernel",
      samples: 3,
      target_sample_ns: 1000,
      max_iterations: 64,
      max_evaluations: scenario === "budget" ? 90 : 10_000,
    },
    clock,
  );
};

/** Every observation kind, from implementations that reuse one output object. */
export const kinds = (): HostOracleGroup<JsonValue, JsonValue> => {
  const shared: number[] = [];
  return {
    group: "kinds",
    reference: {
      id: "oracle",
      run: (input) =>
        input === "unknown"
          ? { kind: "unknown", reason: "no answer" }
          : { kind: "allowed", values: [[1, 2], input] },
    },
    implementations: [
      {
        id: "reused",
        run: (input) => {
          shared.length = 0;
          shared.push(1, input === "two" ? 2 : 3);
          return { kind: "value", value: shared };
        },
      },
      {
        id: "echo",
        measure: async (input, iterations) => ({
          observation: { kind: "value", value: input },
          elapsed_ns: 1,
          iterations,
          checked: "every",
        }),
      },
      {
        id: "throws",
        run: () => {
          throw new Error("device lost");
        },
      },
      { id: "nan", run: () => ({ kind: "value", value: Number.NaN }) },
      {
        id: "invalid",
        run: async () => ({ kind: "invalid", reason: "unsupported" }),
      },
    ],
    cases: [
      { id: "two", input: "two" },
      { id: "nested", input: { b: [1.5, -0.25, 1e300], a: null } },
      { id: "unknown", input: "unknown" },
    ],
  };
};

export const recorder = (oracle: Oracle) => {
  const exchanges: { request: OracleRequest; report: unknown }[] = [];
  return {
    exchanges,
    oracle: {
      check: (request) => {
        const report = oracle.check(request);
        exchanges.push({ request: structuredClone(request), report });
        return report;
      },
    } satisfies Oracle,
  };
};
