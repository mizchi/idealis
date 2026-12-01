import { readFileSync } from "node:fs";
import type { Input, Outcome } from "../nesting-chains/outcome.js";

export type Route = "ts-v1" | "ts-v2" | "rust-v1" | "rust-v2";
export const routes: readonly Route[] = [
  "ts-v1",
  "ts-v2",
  "rust-v1",
  "rust-v2",
];

export type Observed = Readonly<Record<Route, Outcome>>;

export interface TlcResponse {
  readonly kind: "true" | "false" | "error";
  readonly message?: string;
}

export interface Case {
  readonly name: string;
  readonly expression: string;
  readonly tlc: TlcResponse;
  readonly observed: Observed;
}

export interface Reproduction {
  readonly name: keyof typeof reproductionInvariants;
  readonly observed: Observed;
}

export interface Fixture {
  readonly cases: readonly Case[];
  readonly reproductions: readonly Reproduction[];
}

export const fixturePath = "fixtures/set-operators/cases.json";

export const readFixture = (): Fixture =>
  JSON.parse(readFileSync(fixturePath, "utf8"));

const constants = "M1, M2, M3, A_1, t_1, t_2, u_1";

export const caseInput = (expression: string, irVersion: 1 | 2): Input => ({
  source: `---- MODULE SetOperators ----\nEXTENDS Integers, Sequences, FiniteSets\nCONSTANTS ${constants}\nVARIABLE x\nInit == x = 0\nNext == x' = x\nInv == ${expression}\n====\n`,
  config:
    "INIT Init\nNEXT Next\nINVARIANT Inv\nCONSTANTS M1 = M1 M2 = M2 M3 = M3 A_1 = A_1 t_1 = t_1 t_2 = t_2 u_1 = u_1\nCHECK_DEADLOCK FALSE\n",
  irVersion,
});

export const reproductionRows = 40;
export const reproductionLimit = 5;

export const reproductionInvariants = {
  cap: "Rows(a) \\cap Rows(b + 1000) = {}",
  cup: "Cardinality(Rows(a) \\cup Rows(b)) >= 25",
  eq: "Rows(a) # Rows(a + 1)",
  full: "/\\ Rows(a) # Rows(a + 1)\n       /\\ Cardinality(Rows(a) \\cup Rows(b)) >= 25\n       /\\ Rows(a) \\cap Rows(b + 1000) = {}",
} as const;

export const reproduction = (
  invariant: keyof typeof reproductionInvariants,
  irVersion: 1 | 2,
): Input => ({
  source: `---- MODULE SeqSets ----\nEXTENDS Integers, Sequences, FiniteSets\nVARIABLES a, b\nRows(x) == {<<i, x, i + x>> : i \\in 0..${reproductionRows - 1}}\nInit == a = 0 /\\ b = 0\nNext == \\/ a < ${reproductionLimit} /\\ a' = a + 1 /\\ b' = b\n        \\/ b < ${reproductionLimit} /\\ b' = b + 1 /\\ a' = a\nInv == ${reproductionInvariants[invariant]}\n====\n`,
  config: "INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE\n",
  irVersion,
});

export const violated = "Constant invariant or property is false";

export const kindOf = (outcome: Outcome): TlcResponse["kind"] =>
  outcome.stage === "result"
    ? "true"
    : outcome.stage === "check" && outcome.message === violated
      ? "false"
      : "error";
