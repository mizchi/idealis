import { isDeepStrictEqual } from "node:util";
import type { SafetyResult } from "../../../packages/idealis/src/contracts.js";
import { decodeSafetyResult } from "../../../packages/idealis/src/safety.js";
import { isRecord } from "../../../packages/idealis/src/trace.js";
import type { Row } from "./corpus.js";

export interface ProcessLog {
  readonly exit: number | null;
  readonly signal: string | null;
  readonly error: string | null;
  readonly stdout: string;
  readonly stderr: string;
}
type Violation =
  | "invariant-violation"
  | "liveness-violation"
  | "property-violation"
  | "deadlock";
type Reference = {
  readonly status:
    | "complete"
    | Violation
    | "empty"
    | "reference-rejected"
    | "reference-error"
    | "timeout";
  readonly states: number | null;
  readonly generated: number | null;
  readonly name?: string;
  readonly length?: number;
};

export function observeTlc(raw: ProcessLog): Reference {
  const frames = new Map<number, string[]>();
  for (const [, number, body] of raw.stdout.matchAll(
    /^@!@!@STARTMSG (\d+):\d+ @!@!@\r?\n([\s\S]*?)\r?\n@!@!@ENDMSG \1 @!@!@\r?$/gm,
  )) {
    const code = Number(number);
    if (body !== undefined)
      frames.set(code, [...(frames.get(code) ?? []), body]);
  }
  const counts =
    /^(\d+) states generated, (\d+) distinct states found, (\d+) states left on queue\./.exec(
      frames.get(2199)?.at(-1) ?? "",
    );
  const states = counts ? Number(counts[2]) : null;
  const generated = counts ? Number(counts[1]) : null;
  if (raw.error === "ETIMEDOUT")
    return { status: "timeout", states, generated };
  if (raw.error || raw.signal || raw.exit === null)
    return { status: "reference-error", states, generated };
  for (const [code, status] of [
    [2107, "invariant-violation"],
    [2108, "property-violation"],
    [2110, "invariant-violation"],
    [2112, "property-violation"],
    [2114, "deadlock"],
    [2116, "liveness-violation"],
  ] as const) {
    const message = frames.get(code)?.[0];
    if (message === undefined) continue;
    const name =
      /^(?:Invariant|Property|Action property) (\S+) is violated/.exec(
        message,
      )?.[1];
    const length =
      code === 2107 || code === 2108 ? 1 : frames.get(2217)?.length;
    return {
      status,
      states,
      generated,
      ...(name ? { name } : {}),
      ...(length ? { length } : {}),
    };
  }
  if (
    frames.has(2193) &&
    frames.has(2186) &&
    counts?.[3] === "0" &&
    raw.exit === 0
  ) {
    return { status: states === 0 ? "empty" : "complete", states, generated };
  }
  const startupFailure =
    /Could not (?:find|create|reserve)|Unable to access jarfile|Exception in thread|OutOfMemoryError|NoClassDefFoundError/.test(
      raw.stderr + raw.stdout,
    );
  return {
    status:
      frames.size && raw.exit !== 0 && !startupFailure
        ? "reference-rejected"
        : "reference-error",
    states,
    generated,
  };
}

type Candidate =
  | { readonly result: SafetyResult }
  | {
      readonly diagnostic: string;
      readonly code?: string;
      readonly category:
        | "candidate-error"
        | "unsupported"
        | "execution-error"
        | "timeout";
    };

export function observeCandidate(raw: ProcessLog): Candidate {
  if (raw.error === "ETIMEDOUT")
    return { category: "timeout", diagnostic: "deadline" };
  if (raw.error || raw.signal || raw.exit !== 0)
    return {
      category: "execution-error",
      diagnostic: String(raw.error ?? raw.signal ?? raw.exit),
    };
  try {
    const reply: unknown = JSON.parse(raw.stdout);
    if (isRecord(reply) && reply.kind === "safety")
      return { result: decodeSafetyResult(reply.result) };
    if (
      isRecord(reply) &&
      reply.kind === "error" &&
      typeof reply.message === "string" &&
      typeof reply.code === "string"
    ) {
      return {
        category: /\bunsupported\b|\bnot supported\b/i.test(reply.message)
          ? "unsupported"
          : "candidate-error",
        diagnostic: reply.message,
        code: reply.code,
      };
    }
    throw new Error("Missing safety result");
  } catch (error) {
    return { category: "execution-error", diagnostic: String(error) };
  }
}

export function compare(
  config: string,
  reference: Reference,
  native: Candidate,
  wasm: Candidate,
): Row {
  const row = (status: Row["status"], ...differences: string[]): Row => ({
    config,
    status,
    differences,
  });
  for (const [route, candidate] of [
    ["native", native],
    ["wasm", wasm],
  ] as const) {
    if (
      "category" in candidate &&
      ["execution-error", "timeout"].includes(candidate.category)
    )
      return row(candidate.category, `${route}: ${candidate.diagnostic}`);
  }
  if (!isDeepStrictEqual(native, wasm))
    return row("backend-difference", "Native and Wasm replies differ");
  if (reference.status === "reference-error" || reference.status === "timeout")
    return row(reference.status);
  if (
    config === "AssignmentNext.cfg" &&
    reference.status === "complete" &&
    reference.states === 2 &&
    reference.generated === 3 &&
    "diagnostic" in native &&
    native.diagnostic === "Read of an unassigned next variable"
  )
    return row("known-difference", "#171: " + native.diagnostic);
  if (reference.status === "reference-rejected")
    return row(
      reference.status,
      "diagnostic" in native
        ? native.diagnostic
        : `Candidate: ${native.result.status}`,
    );
  if ("category" in native) return row(native.category, native.diagnostic);
  const result = native.result;
  if (result.status === "bounded")
    return row("bounded", result.reason ?? "Exploration bounded");
  if (result.status !== reference.status)
    return row(
      "difference",
      `Verdict: TLC ${reference.status}, idealis ${result.status}`,
    );
  if (reference.status === "empty") return row("empty");
  if (reference.status === "complete") {
    if (
      reference.states === result.states &&
      reference.generated === result.generated
    )
      return row("matched");
    const detail = `Counts (distinct/generated): TLC ${reference.states}/${reference.generated}, idealis ${result.states}/${result.generated}`;
    if (
      config === "MinimalSetOfNextStates.cfg" &&
      reference.states === 7 &&
      reference.generated === 57 &&
      result.states === 7 &&
      result.generated === 71
    )
      return row("known-difference", "#171: " + detail);
    return row("difference", detail);
  }
  if (reference.name && reference.name !== result.violation?.name)
    return row(
      "difference",
      `Violation name: TLC ${reference.name}, idealis ${result.violation?.name}`,
    );
  if (
    reference.length &&
    reference.status !== "liveness-violation" &&
    reference.length !== result.violation?.trace.length
  )
    return row(
      "difference",
      `Trace length: TLC ${reference.length}, idealis ${result.violation?.trace.length}`,
    );
  return row("matched");
}

// A periodic TLC liveness check can win the race against a reachable
// deadlock. The follow-up disables periodic liveness checks only.
export function confirmViolationOrder(
  row: Row,
  primary: Reference,
  final: Reference,
  native: Candidate,
): Row {
  if (
    row.status !== "difference" ||
    primary.status !== "liveness-violation" ||
    final.status !== "deadlock" ||
    !("result" in native) ||
    native.result.status !== "deadlock" ||
    final.length === undefined ||
    final.length !== native.result.violation?.trace.length ||
    final.states !== native.result.states ||
    final.generated !== native.result.generated
  )
    return row;
  return {
    ...row,
    status: "violation-order",
    differences: [
      ...row.differences,
      "TLC with -lncheck final reproduces idealis's deadlock, trace length, and state counts",
    ],
  };
}
