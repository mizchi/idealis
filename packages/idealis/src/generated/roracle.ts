// Generated from roracle Rust contracts. Run just oracle-types.
export type JsonValue =
  | number
  | string
  | boolean
  | Array<JsonValue>
  | { [key in string]: JsonValue }
  | null;
export type Status = "matched" | "mismatch" | "invalid" | "unknown" | "error";
export type Observation<T> =
  | { kind: "value"; value: T }
  | { kind: "allowed"; values: Array<T> }
  | { kind: "unknown"; reason: string }
  | { kind: "invalid"; reason: string }
  | { kind: "error"; message: string };
export type WireObservation = Observation<JsonValue>;
export type Case<I> = { id: string; input: I };
export type Comparison<O> = {
  id: string;
  status: Status;
  actual: Observation<O>;
};
export type CaseReport<I, O> = {
  case: Case<I>;
  reference: Observation<O>;
  comparisons: Array<Comparison<O>>;
};
export type CheckReport<I, O> = {
  version: number;
  group: string;
  reference: string;
  implementations: Array<string>;
  status: Status;
  cases: Array<CaseReport<I, O>>;
};
export type OracleInput = {
  id: string;
  input: JsonValue;
  reference: WireObservation;
  actual: Array<WireObservation>;
};
export type OracleRequest = {
  version: number;
  group: string;
  reference: string;
  implementations: Array<string>;
  cases: Array<OracleInput>;
};
export type OracleResponse =
  | { kind: "checked"; report: CheckReport<JsonValue, JsonValue> }
  | { kind: "error"; message: string };
export type Span = {
  name: string;
  /**
   * The time source, such as `host` or `gpu`.
   */
  clock: string;
  start_ns: number;
  end_ns: number;
};
export type Workload = {
  /**
   * The value to order cases by, such as the side of a matrix.
   */
  size: number;
  size_unit: string;
  /**
   * The numerator of the throughput.
   */
  amount: number;
  amount_unit: string;
};
export type CheckedOutput = "every" | "first" | "last";
export type TimingBasis = "call" | "kernel" | { span: string };
export type Statistics = {
  mean_ns: number;
  median_ns: number;
  min_ns: number;
  max_ns: number;
};
export type BenchFailure<O> = {
  phase: string;
  case: string;
  implementation: string;
  sample: number | null;
  iteration: number;
  status: Status;
  actual: Observation<O>;
};
export type MeasuredConfig = {
  baseline: string;
  scope: string;
  basis: TimingBasis;
  samples: number;
  /**
   * Calls with one iteration for each target before calibration.
   */
  warmup: number;
  /**
   * Calibration raises the iterations until one call takes this long.
   */
  target_sample_ns: number;
  /**
   * Calibration stops here even if the target time is not reached.
   */
  max_iterations: number;
  /**
   * Limit on iterations over all cases, including the reference, preflight, warmup and calibration.
   */
  max_evaluations: number;
};
export type MeasuredSample = {
  iterations: number;
  /**
   * Host clock time of the call. For a plain function, the sum over its iterations.
   */
  call_ns: number;
  /**
   * Time reported by the implementation. `None` for a plain function.
   */
  kernel_ns: number | null;
  checked: CheckedOutput;
  spans?: Array<Span>;
};
export type MeasuredTarget = {
  id: string;
  /**
   * Iterations requested for each sample. Zero until calibration finishes.
   */
  iterations: number;
  calibration: Array<MeasuredSample>;
  samples: Array<MeasuredSample>;
  /**
   * Per-iteration statistics on the configured basis.
   */
  statistics: Statistics | null;
  /**
   * Baseline median divided by this target's median. Only set on a complete matched run.
   */
  speedup: number | null;
};
export type MeasuredCase = {
  id: string;
  workload?: Workload;
  order: Array<Array<string>>;
  measurements: Array<MeasuredTarget>;
};
export type MeasuredReport<I, O> = {
  preflight: CheckReport<I, O>;
  config: MeasuredConfig;
  status: Status;
  /**
   * Executed iterations, as reported by the implementations.
   */
  evaluations: number;
  cases: Array<MeasuredCase>;
  failure: BenchFailure<O> | null;
};
export type Versioned = { id: string; version: string };
export type DeviceKind = "hardware" | "software";
export type Gpu = {
  adapter?: string;
  backend?: string;
  driver?: string;
  kind?: DeviceKind;
  /**
   * How device times were read, including the unit or the tick period.
   */
  timestamps?: string;
};
export type Provenance = {
  seed?: string;
  generator?: Versioned;
  /**
   * The version of the input set.
   */
  inputs?: Versioned;
  git_sha?: string;
  /**
   * Version of each implementation, by its ID.
   */
  implementations?: { [key in string]: string };
  compiler?: string;
  build_flags?: Array<string>;
  os?: string;
  cpu?: string;
  gpu?: Gpu;
  /**
   * Such as `native`, `node 24.1` or `chromium 140`.
   */
  runtime?: string;
  scope?: string;
};
export type Recorded<R> = {
  version: number;
  provenance: Provenance;
  report: R;
};
