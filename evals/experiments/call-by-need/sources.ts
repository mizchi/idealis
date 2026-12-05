import type { Input } from "../nesting-chains/outcome.js";

const config = "INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE\n";

const input = (source: string, invariantName = "Inv"): Input => ({
  source,
  config: config.replace("Inv", invariantName),
  irVersion: 2,
});

const range = (from: number, to: number): readonly number[] =>
  Array.from({ length: to - from + 1 }, (_, index) => from + index);

export const layersV1 = (levels: number): Input =>
  input(
    [
      "---- MODULE V1 ----",
      "EXTENDS Integers",
      "VARIABLE x",
      "L0(a) == a",
      ...range(1, levels).map(
        (level) => `L${level}(a) == L${level - 1}(a * a)`,
      ),
      `Init == x = L${levels}(1)`,
      "Next == x' = x",
      "Inv == x = 1",
      "====",
      "",
    ].join("\n"),
  );

export const layersV3 = (levels: number): Input => {
  const chain = range(0, levels)
    .map((level) =>
      level === 0
        ? "LET v0 == 1 IN "
        : `LET v${level} == v${level - 1} * v${level - 1} IN `,
    )
    .join("");
  return input(
    `---- MODULE V3 ----\nEXTENDS Integers\nVARIABLE x\nInit == ${chain}x = v${levels}\nNext == x' = x\nInv == x = 1\n====\n`,
  );
};

const recordLayers = (levels: number, step: string): Input =>
  input(
    [
      "---- MODULE Records ----",
      "EXTENDS Integers",
      "VARIABLE x",
      step,
      "L0(r) == r",
      ...range(1, levels).map(
        (level) => `L${level}(r) == L${level - 1}(Step(r))`,
      ),
      `Init == x = L${levels}([a |-> 1, b |-> 1, c |-> 1])`,
      "Next == x' = x",
      "Inv == TRUE",
      "====",
      "",
    ].join("\n"),
  );

export const layersV2 = (levels: number): Input =>
  recordLayers(
    levels,
    "Step(r) == [a |-> r.a * r.b, b |-> r.b * r.c, c |-> r.a * r.c]",
  );

export const layersV4 = (levels: number): Input =>
  recordLayers(
    levels,
    "Step(r) == LET s == [a |-> r.a * r.b, b |-> r.b * r.c, c |-> r.a * r.c] IN [a |-> s.a * s.b, b |-> s.b * s.c, c |-> s.a * s.c]",
  );

export type Family = "V1" | "V2" | "V3" | "V4";

export const closedForm: Readonly<
  Record<
    Exclude<Family, "V3">,
    { readonly slope: number; readonly fixed: number }
  >
> = {
  V1: { slope: 3, fixed: 7 },
  V2: { slope: 17, fixed: 15 },
  V4: { slope: 32, fixed: 15 },
};

export const closedWork = (family: Family, levels: number): number =>
  family === "V3"
    ? 2 ** (levels + 1) + 4
    : closedForm[family].slope * levels + closedForm[family].fixed;

const builders: Readonly<Record<Family, (levels: number) => Input>> = {
  V1: layersV1,
  V2: layersV2,
  V3: layersV3,
  V4: layersV4,
};

export interface LayerCell {
  readonly label: string;
  readonly family: Family;
  readonly levels: number;
  readonly input: Input;
  readonly work: number;
}

const cells = (
  family: Family,
  table: readonly (readonly [number, number])[],
): readonly LayerCell[] =>
  table.map(([levels, work]) => ({
    label: `${family} ${levels}`,
    family,
    levels,
    input: builders[family](levels),
    work,
  }));

const derivedCells = (
  family: Family,
  sizes: readonly number[],
): readonly LayerCell[] =>
  cells(
    family,
    sizes.map((levels) => [levels, closedWork(family, levels)] as const),
  );

export const layerCells: readonly LayerCell[] = [
  ...cells("V1", [
    [1, 10],
    [2, 13],
    [6, 25],
    [10, 37],
    [14, 49],
    [18, 61],
    [22, 73],
  ]),
  ...cells("V3", [
    [1, 8],
    [2, 12],
    [6, 132],
    [10, 2052],
    [14, 32772],
    [18, 524292],
    [22, 8388612],
  ]),
  ...cells("V2", [
    [1, 32],
    [2, 49],
    [4, 83],
    [6, 117],
    [8, 151],
  ]),
  ...cells("V4", [
    [1, 47],
    [2, 79],
    [3, 111],
    [4, 143],
    [5, 175],
  ]),
];

export type LetReach = "previous" | "two-levels";

const letLevel = (level: number, reach: LetReach): string => {
  if (level === 0) return "Base(n)";
  const near = level - 1;
  const far = level === 1 || reach === "previous" ? near : level - 2;
  return `[a |-> r${near}.a + r${far}.b, b |-> r${near}.b + r${far}.a]`;
};

export const letChain = (levels: number, reach: LetReach): Input =>
  input(
    [
      "---- MODULE Chain ----",
      "EXTENDS Integers",
      "VARIABLE x",
      "Base(n) == [a |-> n, b |-> n + 1]",
      `Step(n) == ${range(0, levels)
        .map((level) => `LET r${level} == ${letLevel(level, reach)} IN `)
        .join("")}r${levels}.a`,
      "Init == x = Step(1)",
      "Next == x' = x",
      "Inv == TRUE",
      "====",
      "",
    ].join("\n"),
  );

export interface LetChainCell {
  readonly label: string;
  readonly input: Input;
  readonly work: number;
}

const letChainCells = (
  reach: LetReach,
  sizes: readonly number[],
): readonly LetChainCell[] =>
  sizes.map((levels) => ({
    label: `let-${reach} ${levels}`,
    input: letChain(levels, reach),
    work: 19 + 8 * levels,
  }));

export const letCells: readonly LetChainCell[] = [
  ...letChainCells("previous", [1, 2, 4, 6, 8]),
  ...letChainCells("two-levels", [2, 4, 6, 10]),
];

export const boundaryCells: readonly LayerCell[] = [
  ...derivedCells("V1", [26, 30, 31, 83, 84]),
  ...derivedCells("V2", [10, 11, 12, 41]),
  ...derivedCells("V4", [6, 25]),
];

export const exhaustionCells: readonly {
  readonly label: string;
  readonly input: Input;
}[] = [
  { label: "V3 35", input: layersV3(35) },
  { label: "V3 36", input: layersV3(36) },
];

export type Refusal = "evaluation" | "frontend";

export interface RefusalCell {
  readonly label: string;
  readonly input: Input;
  readonly refusal: Refusal;
}

export const refusalCells: readonly RefusalCell[] = [
  { label: "V1 85", input: layersV1(85), refusal: "evaluation" },
  { label: "V3 37", input: layersV3(37), refusal: "frontend" },
  { label: "V2 42", input: layersV2(42), refusal: "evaluation" },
  { label: "V4 26", input: layersV4(26), refusal: "evaluation" },
];

export const sharingWork = (depth: number): Input => {
  const lines = [
    "---- MODULE Differential ----",
    "EXTENDS Naturals, Sequences",
    "VARIABLE x",
    "Init == x = 0",
    "Next == UNCHANGED x",
    "D0 == TRUE",
    ...range(1, depth).map(
      (level) => `D${level} == D${level - 1} /\\ D${level - 1}`,
    ),
    `Safe == D${depth}`,
    "====",
    "",
  ];
  return input(lines.join("\n"), "Safe");
};

export const closedFunctionHead = (size: number, references: number): Input =>
  input(
    [
      "---- MODULE M ----",
      "EXTENDS Integers",
      `T == IF \\A i \\in 1..${size} : \\A j \\in 1..${size} : i + j > 0 THEN [k \\in 0..2 |-> k] ELSE [k \\in 0..2 |-> 0]`,
      "VARIABLE x",
      `Init == x = ${range(1, references)
        .map((index) => `T[${(index - 1) % 3}]`)
        .join(" + ")}`,
      "Next == x' = x",
      "Inv == x \\in 0..9",
      "====",
      "",
    ].join("\n"),
  );

export const setAsFunReference = (size: number): Input =>
  input(
    [
      "---- MODULE M ----",
      "EXTENDS Integers, Apalache",
      `N == ${size}`,
      "T == SetAsFun({ <<i, i + 1>> : i \\in 0..N })",
      "VARIABLE x",
      "Init == x = 0",
      "Next == \\E d \\in 1..3 : x < N /\\ x' = T[x] + d - 1",
      "Inv == x \\in 0..N + 3",
      "====",
      "",
    ].join("\n"),
  );

export const setAsFunReferenceBefore = {
  states: 103,
  generated: 301,
  work: 12_624_582,
} as const;

export const sharingExhaustionBudget = 256;

export const sharingCells: readonly (readonly [number, number | null])[] = [
  [0, 8],
  [1, 12],
  [2, 20],
  [3, 36],
  [8, 1028],
  [60, null],
];

export const parallelLayers = (levels: number): Input =>
  input(
    [
      "---- MODULE P ----",
      "EXTENDS Integers",
      "VARIABLE x",
      "L0(a) == a",
      ...range(1, levels).map(
        (level) => `L${level}(a) == L${level - 1}(a * a)`,
      ),
      "Init == x \\in 0..31",
      `Next == x' = IF x = 31 THEN 0 ELSE x + L${levels}(1)`,
      "Inv == TRUE",
      "====",
      "",
    ].join("\n"),
  );

export const parallelCell = {
  input: parallelLayers(14),
  states: 32,
  generated: 64,
  work: 1494,
} as const;

export interface ExclusionCell {
  readonly name: string;
  readonly input: Input;
  readonly states: number;
  readonly generated: number;
}

const moduleText = (header: string, body: readonly string[]): string =>
  ["---- MODULE M ----", header, ...body, "====", ""].join("\n");

const exclusion = (
  name: string,
  source: string,
  states: number,
  generated: number,
  checkDeadlock = false,
): ExclusionCell => ({
  name,
  input: {
    ...input(source),
    config: `INIT Init\nNEXT Next\n${checkDeadlock ? "CHECK_DEADLOCK TRUE\n" : "INVARIANT Inv\nCHECK_DEADLOCK FALSE\n"}`,
  },
  states,
  generated,
});

export const exclusionCells: readonly ExclusionCell[] = [
  exclusion(
    "x-prime",
    moduleText("EXTENDS Integers\nVARIABLE x", [
      "Succ(v) == IF v < 3 THEN v + 1 ELSE 0",
      "Check(v) == Succ(v) = v'",
      "Init == x = 0",
      "Next == x' = Succ(x) /\\ Check(x)",
    ]),
    4,
    5,
    true,
  ),
  exclusion(
    "x-enabled-arg",
    moduleText("EXTENDS Integers\nVARIABLE x", [
      "A(v) == \\/ (x' = 1 /\\ v) \\/ (x' = 2 /\\ v)",
      "Init == x = 0",
      "Next == A((ENABLED (x = 1 /\\ x' = x))')",
      "Inv == TRUE",
    ]),
    2,
    3,
  ),
  exclusion(
    "x-next-init",
    moduleText("EXTENDS Integers\nVARIABLES x, y", [
      "F(v) == (x = 0 \\/ x = 1) /\\ y = v",
      "Init == F(x)",
      "Next == UNCHANGED <<x, y>>",
      "Inv == x = y",
    ]),
    2,
    4,
  ),
  exclusion(
    "x-next-next",
    moduleText("EXTENDS Integers\nVARIABLES x, y", [
      "A(v) == \\/ (x' = 1 /\\ y' = v) \\/ (x' = 2 /\\ y' = v)",
      "Init == x = 0 /\\ y = 0",
      "Next == A(x')",
      "Inv == x = y",
    ]),
    3,
    7,
  ),
  exclusion(
    "x-next-nested",
    moduleText("EXTENDS Integers\nVARIABLES x, y", [
      "Id(p) == p",
      "A(v) == \\/ (x' = 1 /\\ y' = v) \\/ (x' = 2 /\\ y' = v)",
      "Init == x = 0 /\\ y = 0",
      "Next == A(Id(x'))",
      "Inv == x = y",
    ]),
    3,
    7,
  ),
  exclusion(
    "x-flat",
    moduleText("EXTENDS Integers\nVARIABLE x", [
      "A(f) == \\/ (x' = 1 /\\ f[1] = 1) \\/ (x' = 2 /\\ f[1] = 2)",
      "Init == x = 0",
      "Next == A([k \\in {1} |-> x'])",
      "Inv == TRUE",
    ]),
    3,
    7,
  ),
  exclusion(
    "x-flat-nested",
    moduleText("EXTENDS Integers\nVARIABLE x", [
      "A(f) == \\/ (x' = 1 /\\ f.g[1] = 1) \\/ (x' = 2 /\\ f.g[1] = 2)",
      "Init == x = 0",
      "Next == A([g |-> [k \\in {1} |-> x']])",
      "Inv == TRUE",
    ]),
    3,
    7,
  ),
  exclusion(
    "x-locals",
    moduleText("EXTENDS Integers\nVARIABLE x", [
      "Ok(s) == \\A i \\in s : LET v == i * 10 IN v + v = 20 * i",
      "Init == x = 0",
      "Next == UNCHANGED x",
      "Inv == Ok({x + 1, x + 2})",
    ]),
    1,
    2,
  ),
  exclusion(
    "x-lazy",
    moduleText("EXTENDS Integers, Sequences\nVARIABLE x", [
      "F(a, b) == a + a",
      "Init == x = 0",
      "Next == UNCHANGED x",
      "Inv == F(x, Head(<<>>)) = 2 * x",
    ]),
    1,
    2,
  ),
];

export const closedSubject = "C == Cardinality({1, 2, 3, 4, 5, 6, 7, 8})";
export const closedTwin = "C == 8";

const closedModule = (constant: string, body: readonly string[]): Input =>
  input(
    [
      "---- MODULE Closed ----",
      "EXTENDS Integers, FiniteSets",
      "VARIABLE x",
      constant,
      ...body,
      "====",
      "",
    ].join("\n"),
  );

export type ClosedShape = "operator" | "action-root" | "let" | "states";

export const closedShapes: Readonly<
  Record<ClosedShape, (constant: string, count: number) => Input>
> = {
  operator: (constant, count) =>
    closedModule(constant, [
      "F(v) == v + C",
      "Init == x = 0",
      "Next == x' = x",
      `Inv == \\A i \\in 1..${count} : F(i) > 0`,
    ]),
  "action-root": (constant, count) =>
    closedModule(constant, [
      "Init == x = 0",
      `Next == \\E i \\in 1..${count} : x' = x /\\ i + C > 0`,
      "Inv == x = 0",
    ]),
  let: (constant, count) =>
    closedModule(constant, [
      "Init == x = 0",
      "Next == x' = x",
      `Inv == \\A i \\in 1..${count} : LET w == i + C IN w > 0`,
    ]),
  states: (constant, count) =>
    closedModule(constant, [
      "F(v) == v + C",
      `Init == x \\in 0..${count - 1}`,
      "Next == x' = x",
      "Inv == F(x) >= 0",
    ]),
};

export const closedCells: readonly {
  readonly shape: ClosedShape;
  readonly counts: readonly number[];
}[] = [
  { shape: "operator", counts: [1, 2, 8, 32] },
  { shape: "action-root", counts: [1, 2, 8, 32] },
  { shape: "let", counts: [1, 2, 8, 32] },
  { shape: "states", counts: [1, 4, 16] },
];
