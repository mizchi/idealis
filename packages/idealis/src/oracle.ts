import type {
  BenchFailure,
  CheckedOutput,
  CheckReport,
  JsonValue,
  MeasuredCase,
  MeasuredConfig,
  MeasuredReport,
  MeasuredSample,
  MeasuredTarget,
  Observation,
  OracleRequest,
  OracleResponse,
  Span,
  Statistics,
  TimingBasis,
  Workload,
} from "./generated/roracle.js";
import { equalValues } from "./trace.js";

export type * from "./generated/roracle.js";

export class OracleError extends Error {
  override readonly name = "OracleError";
}

export type OracleReport = CheckReport<JsonValue, JsonValue>;
export type OracleBenchReport = MeasuredReport<JsonValue, JsonValue>;

export interface Oracle {
  /** Compare collected observations. The verdicts are those of the native `roracle`. */
  check(request: OracleRequest): OracleReport;
}

/** `now` must never go back. It is read in `unit` and recorded in nanoseconds. */
export interface HostClock {
  readonly name: string;
  readonly unit: "ns" | "us" | "ms";
  readonly now: () => number | bigint;
}

/** Nanoseconds since the first reading. */
export interface NanosecondClock {
  readonly name: string;
  readonly now: () => number;
}

type Awaitable<T> = T | Promise<T>;

export interface MeasuredCall<O extends JsonValue = JsonValue> {
  readonly observation: Observation<O>;
  /** Total time of all iterations, without initialization and copies. */
  readonly elapsed_ns: number;
  /** Iterations that were really executed. */
  readonly iterations: number;
  readonly checked: CheckedOutput;
  /** Named intervals. Leave out what could not be measured. */
  readonly spans?: readonly Span[];
}

export type OracleTarget<
  I extends JsonValue = JsonValue,
  O extends JsonValue = JsonValue,
> =
  | {
      readonly id: string;
      readonly run: (input: I) => Awaitable<Observation<O>>;
    }
  | {
      readonly id: string;
      readonly measure: (
        input: I,
        iterations: number,
      ) => Awaitable<MeasuredCall<O>>;
    };

export interface HostOracleGroup<
  I extends JsonValue = JsonValue,
  O extends JsonValue = JsonValue,
> {
  readonly group: string;
  readonly reference: {
    readonly id: string;
    readonly run: (input: I) => Awaitable<Observation<O>>;
  };
  readonly implementations: readonly OracleTarget<I, O>[];
  readonly cases: readonly {
    readonly id: string;
    readonly input: I;
    readonly workload?: Workload;
  }[];
}

const nanosecondsPer = { ns: 1, us: 1e3, ms: 1e6 } as const;

export const nanosecondClock = (clock: HostClock): NanosecondClock => {
  let origin: number | bigint | undefined;
  return {
    name: clock.name,
    now: () => {
      const value = clock.now();
      origin ??= value;
      if (typeof value !== typeof origin)
        throw new OracleError(`Clock ${clock.name} changed its number type`);
      // Subtract first: an absolute time in nanoseconds may exceed 2^53.
      const passed =
        typeof value === "bigint"
          ? Number(value - BigInt(origin))
          : value - Number(origin);
      return Math.round(passed * nanosecondsPer[clock.unit]);
    },
  };
};

/** Collects spans on one clock. A span that throws is not recorded. */
export const createSpanRecorder = (clock: NanosecondClock) => {
  const spans: Span[] = [];
  const end = (name: string, start_ns: number) => {
    spans.push({ name, clock: clock.name, start_ns, end_ns: clock.now() });
  };
  return {
    spans: spans as readonly Span[],
    measure: <T>(name: string, run: () => T): T => {
      const start = clock.now();
      const result = run();
      end(name, start);
      return result;
    },
    measureAsync: async <T>(
      name: string,
      run: () => Promise<T>,
    ): Promise<T> => {
      const start = clock.now();
      const result = await run();
      end(name, start);
      return result;
    },
  };
};

/** Time covered by the spans of one clock, with overlaps counted once. */
export const coveredNanoseconds = (
  spans: readonly Span[],
  clock: string,
): number | undefined => {
  const own = spans.filter((span) => span.clock === clock);
  if (own.length === 0 || own.some((span) => span.end_ns < span.start_ns))
    return undefined;
  let total = 0;
  let reached = 0;
  for (const span of own.toSorted((a, b) => a.start_ns - b.start_ns)) {
    total += Math.max(0, span.end_ns - Math.max(span.start_ns, reached));
    reached = Math.max(reached, span.end_ns);
  }
  return total;
};

/** JSON.stringify would silently turn NaN into null and drop undefined. */
const requireJson = (value: unknown, ancestors: unknown[] = []): void => {
  if (
    value === null ||
    typeof value === "boolean" ||
    (typeof value === "number" && Number.isFinite(value)) ||
    (typeof value === "string" && !/[\uD800-\uDFFF]/u.test(value))
  )
    return;
  const prototype =
    typeof value === "object" ? Object.getPrototypeOf(value) : undefined;
  const plain =
    Array.isArray(value) ||
    prototype === null ||
    (prototype !== undefined && Object.getPrototypeOf(prototype) === null);
  if (!plain || ancestors.includes(value) || ancestors.length >= 128)
    throw new OracleError(
      "Oracle values must be plain JSON without NaN, undefined or cycles",
    );
  const entries = Array.isArray(value)
    ? Array.from(value as unknown[])
    : Object.entries(value as object).flat();
  for (const entry of entries) requireJson(entry, [...ancestors, value]);
};

/** A frozen copy, so that a reused buffer or a changed input cannot alter a record. */
const snapshot = <T>(value: T): T => {
  requireJson(value);
  return JSON.parse(JSON.stringify(value), (_, entry) => Object.freeze(entry));
};

export const createOracleWasm = async (
  source: BufferSource | WebAssembly.Module,
): Promise<Oracle> => {
  const module =
    source instanceof WebAssembly.Module
      ? source
      : await WebAssembly.compile(source);
  if (WebAssembly.Module.imports(module).length > 0)
    throw new OracleError("Oracle Wasm must not need host imports");
  const { exports } = await WebAssembly.instantiate(module, {});
  const {
    memory,
    oracle_abi_version: version,
    oracle_input_resize: resize,
    oracle_dispatch: dispatch,
    oracle_output_ptr: outputPointer,
    oracle_output_len: outputLength,
  } = exports;
  if (
    !(memory instanceof WebAssembly.Memory) ||
    typeof version !== "function" ||
    typeof resize !== "function" ||
    typeof dispatch !== "function" ||
    typeof outputPointer !== "function" ||
    typeof outputLength !== "function" ||
    version() !== 1
  )
    throw new OracleError("Unsupported oracle Wasm ABI");
  const encoder = new TextEncoder();
  const decoder = new TextDecoder();
  return {
    check(request) {
      requireJson(request);
      const input = encoder.encode(JSON.stringify(request));
      if (input.length > 16 * 1024 * 1024)
        throw new OracleError("Oracle request exceeds 16 MiB");
      const pointer: number = resize(input.length);
      if (pointer === 0) throw new OracleError("Invalid oracle input pointer");
      // `resize` and `dispatch` may grow the memory, which detaches earlier views.
      new Uint8Array(memory.buffer, pointer, input.length).set(input);
      dispatch();
      const output = new Uint8Array(
        memory.buffer,
        outputPointer(),
        outputLength(),
      );
      const response: OracleResponse = JSON.parse(decoder.decode(output));
      if (response.kind !== "checked") throw new OracleError(response.message);
      return response.report;
    },
  };
};

const messageOf = (error: unknown) =>
  (error instanceof Error ? error.message : String(error)) || "unknown error";

const observe = async <O extends JsonValue>(
  run: () => Awaitable<Observation<O>>,
): Promise<Observation<O>> => {
  try {
    return snapshot(await run());
  } catch (error) {
    return { kind: "error", message: messageOf(error) };
  }
};

const once = <I extends JsonValue, O extends JsonValue>(
  target: OracleTarget<I, O>,
  input: I,
) =>
  observe(async () =>
    "run" in target
      ? target.run(input)
      : (await target.measure(input, 1)).observation,
  );

/** The parts of a group that do not depend on its input and output. */
interface Identified {
  readonly id: string;
}
interface Identities {
  readonly group: string;
  readonly reference: Identified;
  readonly implementations: readonly Identified[];
  readonly cases: readonly Identified[];
}

const requestOf = (
  group: Identities,
  cases: OracleRequest["cases"],
): OracleRequest => ({
  version: 1,
  group: group.group,
  reference: group.reference.id,
  implementations: group.implementations.map((target) => target.id),
  cases,
});

/** Rejects empty and duplicate identities before any implementation runs. */
const requireGroup = (oracle: Oracle, group: Identities) => {
  const nothing: Observation<JsonValue> = { kind: "value", value: null };
  oracle.check(
    requestOf(
      group,
      group.cases.map(({ id }) => ({
        id,
        input: null,
        reference: nothing,
        actual: group.implementations.map(() => nothing),
      })),
    ),
  );
};

export const checkGroup = async <I extends JsonValue, O extends JsonValue>(
  oracle: Oracle,
  group: HostOracleGroup<I, O>,
): Promise<OracleReport> => {
  requireGroup(oracle, group);
  const cases: OracleRequest["cases"] = [];
  for (const { id, input: original } of group.cases) {
    const input = snapshot(original);
    const reference = await observe(() => group.reference.run(input));
    const actual = [];
    for (const target of group.implementations)
      actual.push(await once(target, input));
    cases.push({ id, input, reference, actual });
  }
  return oracle.check(requestOf(group, cases));
};

/** Run only the implementations against a saved reference. The group's cases are not used. */
export const replayGroup = async <I extends JsonValue, O extends JsonValue>(
  oracle: Oracle,
  group: HostOracleGroup<I, O>,
  saved: OracleReport,
): Promise<OracleReport> => {
  const recorded = requestOf(
    group,
    saved.cases.map((entry) => ({
      id: entry.case.id,
      input: entry.case.input,
      reference: entry.reference,
      actual: entry.comparisons.map((comparison) => comparison.actual),
    })),
  );
  if (!equalValues(oracle.check(recorded), saved))
    throw new OracleError("The saved report is inconsistent or of other code");
  const cases: OracleRequest["cases"] = [];
  for (const entry of recorded.cases) {
    const input = snapshot(entry.input) as I;
    const actual = [];
    for (const target of group.implementations)
      actual.push(await once(target, input));
    cases.push({ ...entry, actual });
  }
  return oracle.check({ ...recorded, cases });
};

const defaults: Omit<MeasuredConfig, "baseline"> = {
  scope: "kernel iterations",
  basis: "kernel",
  samples: 20,
  warmup: 1,
  target_sample_ns: 2_000_000,
  max_iterations: 1 << 20,
  max_evaluations: 1_000_000_000,
};

const integer = (value: number, minimum = 0) =>
  Number.isSafeInteger(value) && value >= minimum;

const requireConfig = (group: Identities, config: MeasuredConfig) => {
  if (
    !integer(config.samples, 1) ||
    !integer(config.warmup) ||
    !integer(config.max_iterations, 1) ||
    !integer(config.target_sample_ns, 1) ||
    !integer(config.max_evaluations, 1) ||
    config.scope.trim() === "" ||
    !group.implementations.some((target) => target.id === config.baseline)
  )
    throw new OracleError(
      "bench needs positive samples, target time and max_iterations, a scope and a registered target baseline",
    );
  const plain = group.implementations.find((target) => "run" in target);
  if (config.basis !== "call" && plain)
    throw new OracleError(
      `${JSON.stringify(plain.id)} reports no kernel time; give it \`measure\` or use the call basis`,
    );
  const calls = 2 + config.warmup + config.samples;
  const minimum =
    (calls * group.implementations.length + 1) * group.cases.length;
  if (minimum > config.max_evaluations)
    throw new OracleError(
      `at least ${minimum} evaluations exceed max_evaluations`,
    );
};

const basisTime = (
  sample: MeasuredSample,
  basis: TimingBasis,
): number | null | undefined => {
  if (basis === "call") return sample.call_ns;
  if (basis === "kernel") return sample.kernel_ns;
  const named = (sample.spans ?? []).filter((span) => span.name === basis.span);
  const clocks = new Set(named.map((span) => span.clock));
  const [clock] = clocks;
  return clock === undefined || clocks.size > 1
    ? undefined
    : coveredNanoseconds(named, clock);
};

/** Aims 20% above the target time, at most ten times the last request. */
const nextIterations = (
  current: number,
  elapsed: number,
  config: MeasuredConfig,
) => {
  const limit = current * 10;
  const aimed =
    elapsed === 0
      ? limit
      : Number(
          (BigInt(current) * BigInt(config.target_sample_ns) * 6n +
            BigInt(elapsed) * 5n -
            1n) /
            (BigInt(elapsed) * 5n),
        );
  return Math.min(
    Math.max(current + 1, Math.min(aimed, limit)),
    config.max_iterations,
  );
};

const sampleOrder = (targets: number, sample: number): number[] => {
  const offset = Math.floor(sample / 2) % targets;
  const order = Array.from(
    { length: targets },
    (_, index) => (offset + index) % targets,
  );
  return sample % 2 === 1 ? order.reverse() : order;
};

const summarize = (values: readonly number[]): Statistics | null => {
  const sorted = values.toSorted((a, b) => a - b);
  const at = (index: number) => sorted[index] ?? Number.NaN;
  if (sorted.length === 0) return null;
  const middle = Math.floor(sorted.length / 2);
  return {
    mean_ns: sorted.reduce((sum, value) => sum + value, 0) / sorted.length,
    median_ns:
      sorted.length % 2 === 0 ? (at(middle - 1) + at(middle)) / 2 : at(middle),
    min_ns: at(0),
    max_ns: at(sorted.length - 1),
  };
};

class Stopped extends Error {
  constructor(readonly failure: BenchFailure<JsonValue>) {
    super();
  }
}

/**
 * Calibrate each implementation, then compare the time per iteration, like `bench_measured`.
 * Implementations and clocks stay on the host. Every call is checked outside its timed part.
 */
export const benchGroup = async <I extends JsonValue, O extends JsonValue>(
  oracle: Oracle,
  group: HostOracleGroup<I, O>,
  options: Partial<MeasuredConfig> & Pick<MeasuredConfig, "baseline">,
  clock: NanosecondClock,
): Promise<OracleBenchReport> => {
  const config: MeasuredConfig = { ...defaults, ...options };
  requireGroup(oracle, group);
  requireConfig(group, config);
  const preflight = await checkGroup(oracle, group);
  const targets = group.implementations;
  let evaluations = group.cases.length * (targets.length + 1);
  let previous = Number.NEGATIVE_INFINITY;

  const time = <T>(run: () => Awaitable<T>) => {
    const start = clock.now();
    const finish = (result: T) => {
      const end = clock.now();
      const elapsed =
        integer(end - start) && start >= previous ? end - start : undefined;
      previous = end;
      return { result, elapsed };
    };
    const result = run();
    // Awaiting a finished result would add a turn of the event loop to its time.
    return result instanceof Promise ? result.then(finish) : finish(result);
  };

  const measureCase = async (
    entry: (typeof group.cases)[number],
    reference: Observation<JsonValue>,
    report: MeasuredCase,
  ) => {
    const input = snapshot(entry.input);
    const fail = (
      phase: string,
      implementation: string,
      sample: number | null,
      iteration: number,
      status: BenchFailure<JsonValue>["status"],
      actual: Observation<JsonValue>,
    ) =>
      new Stopped({
        phase,
        case: entry.id,
        implementation,
        sample,
        iteration,
        status,
        actual,
      });
    const call = async (
      target: OracleTarget<I, O>,
      requested: number,
      phase: string,
      sample: number | null,
    ): Promise<MeasuredSample> => {
      const unmeasured = (kind: string, iteration: number, reason: string) =>
        fail(kind, target.id, sample, iteration, "unknown", {
          kind: "unknown",
          reason,
        });
      const budget = () =>
        unmeasured("budget", 0, "iterations exceed max_evaluations");
      const badClock = (iteration: number) =>
        unmeasured(
          "clock",
          iteration,
          "clock must advance monotonically without overflow",
        );
      const judge = (actual: Observation<JsonValue>, iteration: number) => {
        const { status } = oracle.check({
          version: 1,
          group: group.group,
          reference: group.reference.id,
          implementations: [target.id],
          cases: [{ id: entry.id, input: null, reference, actual: [actual] }],
        });
        if (status !== "matched")
          throw fail(phase, target.id, sample, iteration, status, actual);
      };
      if (evaluations + requested > config.max_evaluations) throw budget();
      if ("run" in target) {
        let total = 0;
        for (let iteration = 0; iteration < requested; iteration++) {
          let elapsed: number | undefined;
          const actual = await observe(async () => {
            const timed = await time(() => target.run(input));
            elapsed = timed.elapsed;
            return timed.result;
          });
          evaluations++;
          judge(actual, iteration);
          if (elapsed === undefined || !integer(total + elapsed))
            throw badClock(iteration);
          total += elapsed;
        }
        return {
          iterations: requested,
          call_ns: total,
          kernel_ns: null,
          checked: "every",
        };
      }
      let timed: { result: MeasuredCall<O>; elapsed: number | undefined };
      try {
        timed = await time(() => target.measure(input, requested));
        timed.result = {
          ...timed.result,
          observation: snapshot(timed.result.observation),
        };
      } catch (error) {
        const actual = { kind: "error" as const, message: messageOf(error) };
        throw fail(phase, target.id, sample, 0, "error", actual);
      }
      const { observation, elapsed_ns, iterations, checked, spans } =
        timed.result;
      if (integer(iterations)) evaluations += iterations;
      judge(
        observation,
        checked === "last" && integer(iterations, 1) ? iterations - 1 : 0,
      );
      if (!integer(iterations, 1))
        throw unmeasured("iterations", 0, "no iteration was executed");
      if (evaluations > config.max_evaluations) throw budget();
      if (
        timed.elapsed === undefined ||
        !integer(elapsed_ns) ||
        spans?.some((span) => !integer(span.start_ns) || !integer(span.end_ns))
      )
        throw badClock(0);
      return {
        iterations,
        call_ns: timed.elapsed,
        kernel_ns: elapsed_ns,
        checked,
        ...(spans && spans.length > 0 && { spans: [...spans] }),
      };
    };
    const noTime = (
      target: OracleTarget<I, O>,
      sample: number | null,
      elapsed: number | null | undefined,
    ) =>
      fail("clock", target.id, sample, 0, "unknown", {
        kind: "unknown",
        reason:
          elapsed === 0
            ? "the whole sample took 0 ns"
            : `no valid time for the basis ${JSON.stringify(config.basis)}`,
      });

    for (let warmup = 0; warmup < config.warmup; warmup++)
      for (const target of targets) await call(target, 1, "warmup", null);
    const measured = targets.map((target, index) => ({
      target,
      measurement: report.measurements[index] as MeasuredTarget,
    }));
    for (const { target, measurement } of measured) {
      let requested = 1;
      for (;;) {
        const sample = await call(target, requested, "calibration", null);
        measurement.calibration.push(sample);
        const elapsed = basisTime(sample, config.basis);
        if (elapsed === undefined || elapsed === null)
          throw noTime(target, null, elapsed);
        if (elapsed >= config.target_sample_ns) break;
        if (requested === config.max_iterations) {
          if (elapsed === 0) throw noTime(target, null, 0);
          break;
        }
        requested = nextIterations(requested, elapsed, config);
      }
      measurement.iterations = requested;
    }
    for (let sample = 0; sample < config.samples; sample++) {
      const order = sampleOrder(targets.length, sample).flatMap(
        (index) => measured[index] ?? [],
      );
      report.order.push(order.map(({ target }) => target.id));
      for (const { target, measurement } of order) {
        const result = await call(
          target,
          measurement.iterations,
          "sample",
          sample,
        );
        const elapsed = basisTime(result, config.basis);
        if (!elapsed) throw noTime(target, sample, elapsed);
        measurement.samples.push(result);
      }
    }
  };

  const cases = group.cases.map(({ id, workload }): MeasuredCase => ({
    id,
    ...(workload && { workload }),
    order: [],
    measurements: targets.map((target) => ({
      id: target.id,
      iterations: 0,
      calibration: [],
      samples: [],
      statistics: null,
      speedup: null,
    })),
  }));
  let failure: BenchFailure<JsonValue> | null = null;
  if (preflight.status === "matched") {
    try {
      for (const [index, entry] of group.cases.entries()) {
        const reference = preflight.cases[index]?.reference;
        const report = cases[index];
        if (reference && report) await measureCase(entry, reference, report);
      }
    } catch (error) {
      if (!(error instanceof Stopped)) throw error;
      failure = error.failure;
    }
  }
  const status = failure?.status ?? preflight.status;
  for (const { measurements } of cases) {
    for (const target of measurements)
      target.statistics = summarize(
        target.samples.map(
          (sample) =>
            (basisTime(sample, config.basis) ?? Number.NaN) / sample.iterations,
        ),
      );
    const baseline = measurements.find(({ id }) => id === config.baseline);
    if (status === "matched" && baseline?.statistics)
      for (const target of measurements)
        if (target.statistics)
          target.speedup =
            baseline.statistics.median_ns / target.statistics.median_ns;
  }
  return { preflight, config, status, evaluations, cases, failure };
};
