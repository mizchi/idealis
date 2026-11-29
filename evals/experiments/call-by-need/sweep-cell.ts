import { type SpawnSyncReturns, spawnSync } from "node:child_process";
import type { Input } from "../nesting-chains/outcome.js";

export const cellLimitMs = 300_000;

export type Termination =
  | { readonly kind: "exit"; readonly status: number }
  | { readonly kind: "timeout"; readonly limitMs: number }
  | { readonly kind: "signal"; readonly signal: string }
  | { readonly kind: "spawn-error"; readonly code: string };

export interface SavedCell {
  readonly stage: "compile" | "check";
  readonly maxWork: number;
  readonly termination: Termination;
  readonly reply: string | null;
}

type Run = Pick<SpawnSyncReturns<string>, "status" | "signal" | "error">;

export const terminationOf = (run: Run, limitMs: number): Termination => {
  const code =
    run.error && "code" in run.error ? String(run.error.code) : undefined;
  if (code === "ETIMEDOUT") return { kind: "timeout", limitMs };
  if (run.error) return { kind: "spawn-error", code: code ?? run.error.name };
  if (run.signal) return { kind: "signal", signal: run.signal };
  return { kind: "exit", status: run.status ?? -1 };
};

const firstLine = (run: SpawnSyncReturns<string>): string | null =>
  typeof run.stdout === "string" ? (run.stdout.split("\n")[0] ?? "") : null;

export const sweepCell = (
  binary: string,
  input: Input,
  maxWork: number,
  limitMs: number = cellLimitMs,
  now: () => number = Date.now,
): SavedCell => {
  const deadline = now() + limitMs;
  const step = (request: unknown): SpawnSyncReturns<string> =>
    spawnSync(binary, [], {
      input: `${JSON.stringify({ version: 1, request })}\n`,
      encoding: "utf8",
      maxBuffer: 1 << 28,
      timeout: Math.max(1, deadline - now()),
    });
  const finished = (
    stage: SavedCell["stage"],
    run: SpawnSyncReturns<string>,
  ): SavedCell => {
    const termination = terminationOf(run, limitMs);
    return {
      stage,
      maxWork,
      termination,
      reply: termination.kind === "exit" ? firstLine(run) : null,
    };
  };

  const compiled = step({
    kind: "compile-tla",
    source: input.source,
    config: input.config,
    irVersion: 2,
  });
  const compile = finished("compile", compiled);
  if (compile.termination.kind !== "exit" || compile.termination.status !== 0)
    return compile;
  const reply = JSON.parse(compile.reply ?? "null");
  if (reply?.kind !== "compiled" || reply.program === undefined) return compile;
  return finished(
    "check",
    step({
      kind: "check-safety",
      program: reply.program,
      bounds: { maxDepth: 64, maxStates: 100, maxWork },
    }),
  );
};
