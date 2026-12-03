// Types for the idealis stdio driver adapter (docs/stdio-driver.md).

/** A portable value (tagged JSON). Values built by this module are frozen. */
export type Value =
  | { readonly type: "null" }
  | { readonly type: "bool"; readonly value: boolean }
  | {
      readonly type: "int" | "string" | "bytes" | "model-value";
      readonly value: string;
    }
  | {
      readonly type: "list" | "set";
      readonly value: readonly Value[];
    }
  | {
      readonly type: "record";
      readonly value: readonly (readonly [string, Value])[];
    }
  | {
      readonly type: "map";
      readonly value: readonly (readonly [Value, Value])[];
    };

export class InvalidValue extends Error {}

/** Validates and returns the canonical (sorted, deduplicated, frozen) form. */
export function canonicalize(v: unknown): Value;
/** Canonical JSON text of a value. */
export function encodeCanonical(v: unknown): string;
/** Parses tagged JSON text into a canonical value. */
export function decode(text: string): Value;

export function vnull(): Value;
export function vbool(b: boolean): Value;
/** A safe integer, a bigint, or a canonical decimal string. */
export function vint(n: number | bigint | string): Value;
export function vstring(s: string): Value;
export function vmodel(name: string): Value;
export function vbytes(bytes: Uint8Array): Value;
export function vlist(items: readonly Value[]): Value;
export function vset(items: readonly Value[]): Value;
export function vrecord(
  fields:
    | Readonly<Record<string, Value>>
    | readonly (readonly [string, Value])[],
): Value;
export function vmap(pairs: readonly (readonly [Value, Value])[]): Value;

export function asBool(v: Value): boolean;
export function asInt(v: Value): bigint;
export function asString(v: Value): string;
export function asModelValue(v: Value): string;
export function asBytes(v: Value): Uint8Array;

/** Native JS value of a portable value (int: number when safe, else bigint). */
export function toNative(v: Value): unknown;
/** Portable value of null, boolean, integer, bigint, string, Uint8Array, Array, Set, Map or plain object. */
export function fromNative(x: unknown): Value;

export const PROTOCOL: "idealis.stdio-driver";
export const VERSION: 1;

type MaybePromise<T> = T | Promise<T>;

/** One invoke or return of a `run` response. */
export interface RunEvent {
  readonly process: number;
  readonly index: number;
  readonly kind: "invoke" | "return";
  /** A decimal integer timestamp of one clock shared by all processes. */
  readonly at: string | number | bigint;
  /** Required for kind "return". */
  readonly observation?: Value;
}

export interface DriverCallbacks {
  /** Called on hello with the model name. */
  hello?(model: string | undefined): MaybePromise<void>;
  /** Puts the SUT back in its initial state and returns its observation. */
  reset(caseNo: number): MaybePromise<Value>;
  /** Performs one action and returns the observation. */
  step(action: Value, caseNo: number, index: number): MaybePromise<Value>;
  /** Runs the processes concurrently (op run). Omit to reject the op. */
  run?(processes: Value[][], caseNo: number): MaybePromise<readonly RunEvent[]>;
  /** Called at the end of a case. */
  end?(caseNo: number): MaybePromise<void>;
}

export interface DriverOptions {
  input?: NodeJS.ReadableStream;
  output?: NodeJS.WritableStream;
}

/** The response object for one request line, or undefined for a blank line. */
export function handleLine(
  callbacks: DriverCallbacks,
  line: string,
): Promise<Record<string, unknown> | undefined>;

/**
 * Serves the protocol until EOF (stdin / stdout by default) and resolves to
 * the number of requests answered. Stray writes to stdout go to stderr.
 */
export function runDriver(
  callbacks: DriverCallbacks,
  options?: DriverOptions,
): Promise<number>;

export interface SchedulerOptions {
  /** Mixed with the case number to pick gates. Default 1. */
  seed?: number;
  /** "seeded" interleaves; "serial" runs processes one after another. */
  mode?: "seeded" | "serial";
  /** Wait for work outside gates before reporting a deadlock. Default 2000. */
  idleTimeoutMs?: number;
}

export class Scheduler {
  constructor(options?: SchedulerOptions);
  /** The number of parked gates. */
  readonly pending: number;
  /** An await point for the SUT; resolves when the scheduler opens it. */
  gate(): Promise<void>;
  /** Drops every parked gate. */
  reset(): void;
  /** Calls fn and opens gates in arrival order until it settles. */
  complete<T>(fn: () => MaybePromise<T>): Promise<T>;
  /** Runs the processes cooperatively and returns the events of op run. */
  run(
    processes: readonly (readonly Value[])[],
    call: (
      action: Value,
      process: number,
      index: number,
    ) => MaybePromise<Value>,
    caseNo?: number,
  ): Promise<RunEvent[]>;
}
