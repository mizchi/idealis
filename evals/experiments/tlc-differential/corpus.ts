import { readFile } from "node:fs/promises";

export interface Input {
  readonly name: string;
  readonly family: "value" | "graph" | "control";
  readonly source: string;
  readonly config: string;
  readonly seed?: number;
  readonly expectedRejection?: true;
  readonly goldenFrontendParity?: true;
  readonly irVersion?: 1 | 2;
}
export const operatorSharingNames = [
  "sharing-chain-10",
  "sharing-chain-20",
  "sharing-chain-30",
  "sharing-chain-60",
  "sharing-work-60",
  "sharing-lexical-capture",
  "sharing-binder-quantifier",
  "sharing-binder-function",
  "sharing-binder-filter",
  "sharing-binder-map-set",
  "sharing-binder-fold-sequence",
  "sharing-binder-fold-set",
  "sharing-binder-tuple-pattern",
  "sharing-unused-argument",
  "sharing-used-argument",
  "sharing-prime",
  "sharing-enabled",
  "sharing-unchanged-alias",
  "sharing-unchanged-parameter",
  "sharing-unchanged-nested",
  "sharing-generative-except",
  "sharing-generative-except-control",
  "sharing-generative-binder",
  "sharing-generative-binder-control",
  "sharing-generative-membership",
  "sharing-generative-membership-alias",
  "sharing-generative-binder-exact",
  "sharing-generative-binder-exact-control",
  "sharing-action-frame-exists",
  "sharing-action-frame-two-variables",
  "sharing-action-frame-binder-actual",
  "sharing-action-frame-except",
  "sharing-action-frame-except-control",
  "sharing-action-frame-shadow",
  "sharing-action-frame-enabled",
  "sharing-action-frame-enabled-value",
  "sharing-action-frame-temporal",
  "sharing-action-frame-prime",
  "sharing-action-frame-generative",
  "sharing-temporal-true-step3e-b",
  "sharing-temporal-forall-step3e-b",
] as const;
export const operatorSharingCases = async (): Promise<readonly Input[]> =>
  Promise.all(
    operatorSharingNames.map(async (name) => ({
      name,
      family: "control" as const,
      goldenFrontendParity: true as const,
      irVersion: 2 as const,
      source: await readFile(
        `fixtures/tlc-operator-sharing/${name}/Differential.tla`,
        "utf8",
      ),
      config: await readFile(
        `fixtures/tlc-operator-sharing/${name}/Differential.cfg`,
        "utf8",
      ),
    })),
  );
export const seeds = { development: 0x15a1, confirmation: 0x15c3 } as const;
const value = (name: string, expression: string): Input => ({
  name,
  family: "value",
  ...(["string-len-supplementary", "string-tail-prefix"].includes(name)
    ? { expectedRejection: true }
    : {}),
  source: `---- MODULE Differential ----\nEXTENDS Integers, Sequences, FiniteSets\nVARIABLE x\nInit == x = (${expression})\nNext == UNCHANGED x\nProp == x # x\n====`,
  config: "INIT Init\nNEXT Next\nINVARIANT Prop\nCHECK_DEADLOCK FALSE",
});
const foldValue = (
  name: string,
  expression: string,
  definitions = "Op(a, b) == Append(a, b)",
): Input => ({
  name: `fold-${name}`,
  family: "value",
  goldenFrontendParity: true,
  source: `---- MODULE Differential ----\nEXTENDS Integers, Sequences, FiniteSets, Apalache\nVARIABLE x\n${definitions}\nInit == x = (${expression})\nNext == UNCHANGED x\nProp == x # x\n====`,
  config: "INIT Init\nNEXT Next\nINVARIANT Prop\nCHECK_DEADLOCK FALSE",
});
export const foldCases = (): readonly Input[] => [
  foldValue(
    "equality-entry-error",
    "ApaFoldSet(Op, FALSE, {F})",
    "F == [i \\in {0, 2} |-> TRUE]\nG == [i \\in {0, 3} |-> 0]\nOp(a, b) == b = G",
  ),
  foldValue(
    "sequence-values",
    'ApaFoldSeqLeft(Op, <<>>, <<"z", [a |-> 1], "A">>)',
  ),

  foldValue("set-integers", "ApaFoldSet(Op, <<>>, {3, -2, 0, -7, 1})"),
  foldValue("set-booleans", "ApaFoldSet(Op, <<>>, {TRUE, FALSE})"),
  foldValue(
    "set-tuples",
    "ApaFoldSet(Op, <<>>, {<<2>>, <<1, 0>>, <<>>, <<1>>, <<0, 9>>, <<0, 1>>})",
  ),
  foldValue(
    "set-sets",
    "ApaFoldSet(Op, <<>>, {{2}, {1, 0}, {}, {-1}, {0}, {0, 2}})",
  ),
  foldValue(
    "sequence-left",
    "ApaFoldSeqLeft(Op, 20, <<3, 1, 4>>)",
    "Op(a, b) == a * 10 + b",
  ),
  foldValue("empty-set", "ApaFoldSet(Op, 7, {})", "Op(a, b) == Head(<<>>)"),
  foldValue(
    "empty-sequence",
    "ApaFoldSeqLeft(Op, 9, <<>>)",
    "Op(a, b) == Head(<<>>)",
  ),
  foldValue(
    "let-operator",
    "LET offset == 10 Op(a, b) == Append(a, b + offset) IN ApaFoldSet(Op, <<>>, {2, 1})",
    "",
  ),
  foldValue(
    "nested",
    "LET Op(a, b) == a + ApaFoldSeqLeft(Sub, b, <<1>>) IN ApaFoldSet(Op, 0, {3, 2})",
    "Sub(a, b) == a - b",
  ),
  foldValue(
    "bound-capture",
    "[n \\in {2, 3} |-> LET Op(a, b) == a + b + n IN ApaFoldSeqLeft(Op, 0, <<1>>)]",
    "",
  ),
  foldValue(
    "set-recursive-values",
    "ApaFoldSet(Op, <<>>, {<<{2, 1}, <<FALSE>>>>, <<{0}, <<TRUE>>>>})",
  ),
  foldValue(
    "sequence-functions",
    "ApaFoldSeqLeft(Op, <<>>, <<[i \\in {0} |-> 1], <<2>>, {FALSE}, TRUE, 3>>)",
  ),
  foldValue(
    "set-functions",
    "ApaFoldSet(Op, <<>>, {[i \\in {0, 2} |-> 9], [i \\in {0, 3} |-> 0], [i \\in {0} |-> -1]})",
  ),
  foldValue(
    "set-interval-functions-safe",
    "ApaFoldSet(Op, <<>>, {[i \\in {-2147483647} |-> 0], [i \\in 0..0 |-> 1]})",
  ),
  foldValue(
    "set-recursive-functions",
    "ApaFoldSet(Op, <<>>, {<<{[i \\in {0, 2} |-> 9]}>>, <<{[i \\in {0, 3} |-> 0]}>>})",
  ),
  foldValue(
    "set-wide-integers",
    "ApaFoldSet(Op, <<>>, {-2147483647 - 1, 2147483647})",
  ),
  foldValue(
    "set-wide-function-values",
    "ApaFoldSet(Op, <<>>, {[i \\in {0} |-> -2147483647 - 1], [i \\in {0} |-> 2147483647]})",
  ),
  foldValue(
    "set-wide-tuple-values",
    "ApaFoldSet(Op, <<>>, {<<-2147483647 - 1>>, <<2147483647>>})",
  ),
  ...(["direct", "tuple", "set"] as const).map((container) => {
    const element = "[i \\in {0} |-> 0]";
    const member = {
      direct: element,
      tuple: `<<${element}>>`,
      set: `{${element}}`,
    }[container];
    return foldValue(
      `unsupported-function-${container}`,
      `ApaFoldSet(Op, <<>>, {${member}})`,
    );
  }),
  ...(["ApaFoldSet", "ApaFoldSeqLeft"] as const).map((operator): Input => ({
    name: `fold-own-${operator}`,
    family: "value",
    goldenFrontendParity: true,
    source: `---- MODULE Differential ----\nVARIABLE x\n${operator}(a, b, c) == b\nInit == x = ${operator}(0, 7, {})\nNext == UNCHANGED x\nProp == x # x\n====`,
    config: "INIT Init\nNEXT Next\nINVARIANT Prop\nCHECK_DEADLOCK FALSE",
  })),
  {
    name: "fold-next-action",
    family: "graph",
    goldenFrontendParity: true,
    source:
      "---- MODULE Differential ----\nEXTENDS Integers, Apalache\nVARIABLE x\nOp(a, b) == a - b\nInit == x = 5\nNext == IF x = 5 THEN x' = ApaFoldSeqLeft(Op, x, <<2, 1>>) ELSE UNCHANGED x\nSafe == x > 0\n====",
    config: "INIT Init\nNEXT Next\nINVARIANT Safe",
  },
];
export const foldOrderControls = (): readonly Input[] => [
  ...(
    [
      ["string", '"only"'],
      ["record", "[field |-> 0]"],
    ] as const
  ).flatMap(([kind, element]) =>
    (
      [
        ["direct", element],
        ["tuple", `<<${element}>>`],
        ["set", `{${element}}`],
      ] as const
    ).map(([container, member]) =>
      foldValue(
        `unsupported-${kind}-${container}`,
        `ApaFoldSet(Op, <<>>, {${member}})`,
      ),
    ),
  ),
  ...(
    [
      ["set-strings", 'ApaFoldSet(Op, <<>>, {"b", "a", "A", "aa", "B", ""})'],
      [
        "set-strings-reversed",
        'ApaFoldSet(Op, <<>>, {"", "B", "aa", "A", "a", "b"})',
      ],
      [
        "set-records",
        "ApaFoldSet(Op, <<>>, {[a |-> 2], [a |-> 1, b |-> 0], [a |-> 1]})",
      ],
      [
        "set-record-fields",
        "ApaFoldSet(Op, <<>>, {[zeta |-> 0], [alpha |-> 0]})",
      ],
      ["set-nested-strings", 'ApaFoldSet(Op, <<>>, {<<"b">>, <<"a">>})'],
      ["set-sets-of-strings", 'ApaFoldSet(Op, <<>>, {{"b"}, {"a"}})'],
      [
        "set-functions-with-strings",
        'ApaFoldSet(Op, <<>>, {[i \\in {0} |-> "b"], [i \\in {0} |-> "a"]})',
      ],
      [
        "set-functions-with-records",
        "ApaFoldSet(Op, <<>>, {[i \\in {0} |-> [a |-> 0]]})",
      ],
      [
        "set-interval-functions",
        "ApaFoldSet(Op, <<>>, {[i \\in {-2147483647 - 1} |-> 0], <<1>>})",
      ],
      [
        "set-explicit-functions",
        "ApaFoldSet(Op, <<>>, {[i \\in {-2147483647} |-> 0], [i \\in {1} |-> 1]})",
      ],
      [
        "set-wide-recursive-functions",
        "ApaFoldSet(Op, <<>>, {<<{[i \\in {-2147483647 - 1} |-> 0]}>>, <<{[i \\in {0} |-> 1]}>>})",
      ],
      [
        "set-wide-single-function",
        "ApaFoldSet(Op, <<>>, {[i \\in {-2147483647 - 1, 0} |-> 0]})",
      ],
      [
        "set-boolean-function-keys",
        "ApaFoldSet(Op, <<>>, {[i \\in {FALSE} |-> 0]})",
      ],
    ] as const
  ).map(([name, expression]) => foldValue(name, expression)),
  foldValue("set-mixed-kinds", 'ApaFoldSet(Op, <<>>, {TRUE, 0, "a"})'),
];
const independentSet = '{"b", "a", "A", "aa", "B", ""}';
const zetaAlpha = "{[zeta |-> 0], [alpha |-> 0]}";
const fieldRecords = "{[a |-> 2], [a |-> 1, b |-> 0], [a |-> 1]}";
export const foldIndependentControls = (): readonly Input[] => [
  foldValue(
    "independent-count-records",
    `ApaFoldSet(Op, 0, ${zetaAlpha})`,
    "Op(a, b) == a + 1",
  ),
  foldValue(
    "independent-count-strings",
    `ApaFoldSet(Op, 0, ${independentSet})`,
    "Op(a, b) == a + 1",
  ),
  foldValue(
    "independent-constant",
    'ApaFoldSet(Op, 0, {"b", "a"})',
    "Op(a, b) == <<a>>",
  ),
  foldValue(
    "independent-overflow",
    `ApaFoldSet(Op, 2147483646, ${zetaAlpha})`,
    "Op(a, b) == a + 1",
  ),
  {
    ...foldValue("independent-issue", "ApaFoldSet(Step, 0, Rs)", ""),
    source:
      "---- MODULE Differential ----\nEXTENDS Integers, Apalache\n\nRs == {[zeta |-> 0], [alpha |-> 0]}\n\nStep(acc, r) == acc + 1\n\nVARIABLE x\n\nInit == x = ApaFoldSet(Step, 0, Rs)\nNext == x' = x\n\nProp == x # 2\n====",
  },
  {
    name: "fold-independent-next",
    family: "graph",
    goldenFrontendParity: true,
    source:
      "---- MODULE Differential ----\nEXTENDS Integers, Apalache\nVARIABLE x\nOp(a, b) == a + 1\nInit == x = 0\nNext == IF x < 4 THEN x' = ApaFoldSet(Op, x, {[a |-> 1], [b |-> 2]}) ELSE UNCHANGED x\nSafe == x # 4\n====",
    config: "INIT Init\nNEXT Next\nINVARIANT Safe",
  },
  foldValue(
    "independent-union-records",
    `ApaFoldSet(Op, {}, ${zetaAlpha})`,
    "Op(a, b) == a \\union {b}",
  ),
  foldValue(
    "independent-union-strings",
    `ApaFoldSet(Op, {}, ${independentSet})`,
    "Op(a, b) == a \\union {b}",
  ),
  foldValue(
    "independent-union-left",
    'ApaFoldSet(Op, {}, {<<"b">>, <<"a">>})',
    "Op(a, b) == {<<b>>} \\cup a",
  ),
  foldValue(
    "independent-union-project",
    `ApaFoldSet(Op, {}, ${fieldRecords})`,
    "Op(a, b) == a \\union {b.a}",
  ),
  foldValue(
    "independent-union-if",
    `ApaFoldSet(Op, {}, ${fieldRecords})`,
    "Op(a, b) == IF b.a > 1 THEN a \\union {b} ELSE a",
  ),
  foldValue(
    "independent-union-variants",
    'ApaFoldSet(Op, {}, {[tag |-> "B", value |-> 1], [tag |-> "A", value |-> 2]})',
    "Op(a, b) == a \\union {b.value}",
  ),
  foldValue(
    "independent-union-let",
    'LET Op(a, b) == a \\union {b} IN ApaFoldSet(Op, {}, {"b", "a"})',
    "",
  ),
  foldValue(
    "independent-union-nested",
    "ApaFoldSet(Op, {}, {[w |-> 2], [w |-> 3]})",
    "Inner(xs, y) == xs \\union {y.v}\nOp(a, b) == a \\union ApaFoldSet(Inner, {}, {[v |-> 1], [v |-> b.w]})",
  ),
  foldValue(
    "singleton-last",
    "ApaFoldSet(Op, 0, {[zeta |-> 0]})",
    "Op(a, b) == b",
  ),
  foldValue(
    "singleton-error",
    'ApaFoldSet(Op, 0, {"only"})',
    "Op(a, b) == Head(<<>>)",
  ),
  foldValue(
    "independent-union-error",
    "ApaFoldSet(Op, {}, {[a |-> 1], [b |-> 2]})",
    "Op(a, b) == a \\union {b.a}",
  ),
  foldValue(
    "independent-union-nonset",
    'ApaFoldSet(Op, 0, {"b", "a"})',
    "Op(a, b) == a \\union {b}",
  ),
  foldValue(
    "dependent-last",
    `ApaFoldSet(Op, 0, ${zetaAlpha})`,
    "Op(a, b) == b",
  ),
  foldValue(
    "dependent-reads-acc",
    'ApaFoldSet(Op, {}, {"b", "a"})',
    "Op(a, b) == a \\union {<<b, Cardinality(a)>>}",
  ),
  foldValue(
    "dependent-if-leaf",
    'ApaFoldSet(Op, {}, {"b", "a"})',
    'Op(a, b) == IF b = "a" THEN {b} ELSE a \\union {b}',
  ),
  foldValue(
    "dependent-sum",
    "ApaFoldSet(Op, 0, {[v |-> 1], [v |-> 2]})",
    "Op(a, b) == a + b.v",
  ),
];
const foldVariantValue = (
  name: string,
  expression: string,
  definitions: string,
): Input => ({
  name: `fold-selector-${name}`,
  family: "value",
  source: `---- MODULE Differential ----\nEXTENDS Integers, Sequences, FiniteSets, Apalache, Variants\nVARIABLE x\n${definitions}\nInit == x = (${expression})\nNext == UNCHANGED x\nProp == x # x\n====`,
  config: "INIT Init\nNEXT Next\nINVARIANT Prop\nCHECK_DEADLOCK FALSE",
});
const pickClear =
  'Pick(g, e) == CASE VariantTag(e) = "ClearX" -> VariantGetUnsafe("ClearX", e) [] OTHER -> g';
const clearStore = '{Variant("ClearX", 7), Variant("StoreX", 3)}';
const effs =
  'Effs == {Variant("ClearX", 7), Variant("StoreX", 3), Variant("ClearX", 9)}';
const quintArms = (leaf: string) =>
  `L2(g, e) == CASE VariantTag(e) = "ClearX" -> LET L0(v_1) == ${leaf} IN L0((VariantGetUnsafe("ClearX", e))) [] OTHER -> (LET L1(id__2) == g IN L1({}))`;
const pickRecord = (intern: string, name: string) =>
  foldVariantValue(
    name,
    'ApaFoldSet(Pick, Variant("Alpha", 0), Effs)',
    `Intern == ${intern}\nEffs == {Variant("Write", Variant("Alpha", 1)), Variant("Write", Variant("Beta", 1)), Variant("Other", Variant("Alpha", 5))}\nPick(g, e) == CASE VariantTag(e) = "Write" -> VariantGetUnsafe("Write", e) [] OTHER -> g`,
  );
const pickString = (intern: string, name: string) =>
  foldVariantValue(
    name,
    'ApaFoldSet(Pick, "none", {Variant("Write", "Alpha"), Variant("Write", "Beta"), Variant("Other", "Alpha")})',
    `Intern == ${intern}\nPick(g, e) == CASE VariantTag(e) = "Write" -> VariantGetUnsafe("Write", e) [] OTHER -> g`,
  );
const equalLeaf = (intern: string, name: string) =>
  foldVariantValue(
    name,
    'ApaFoldSet(Pick, 7, {Variant("ClearX", 0), Variant("StoreX", 0)})',
    `${intern}Pick(g, e) == CASE VariantTag(e) = "ClearX" -> 7 [] VariantTag(e) = "StoreX" -> 9 [] OTHER -> g`,
  );
const firstWins = (intern: string, name: string) =>
  foldVariantValue(
    name,
    `ApaFoldSet(Pick, -1, ${clearStore})`,
    `${intern}Pick(g, e) == CASE g < 0 /\\ VariantTag(e) = "ClearX" -> VariantGetUnsafe("ClearX", e) [] g < 0 /\\ VariantTag(e) = "StoreX" -> VariantGetUnsafe("StoreX", e) [] OTHER -> g`,
  );
const errorPick = (intern: string, name: string) =>
  foldVariantValue(
    name,
    'ApaFoldSet(Pick, -1, {Variant("ClearX", 7), Variant("StoreX", 3), Variant("Zed", 1)})',
    `${intern}Pick(g, e) == CASE VariantTag(e) = "ClearX" -> VariantGetUnsafe("ClearX", e) [] VariantTag(e) = "StoreX" -> g`,
  );
export const foldSelectorVariantControls = (): readonly Input[] => [
  foldVariantValue(
    "pick-one",
    `ApaFoldSet(Pick, -1, ${clearStore})`,
    pickClear,
  ),
  foldVariantValue(
    "pick-none",
    'ApaFoldSet(Pick, -1, {Variant("StoreX", 7), Variant("StoreY", 3)})',
    pickClear,
  ),
  foldVariantValue(
    "pick-many",
    "ApaFoldSet(Pick, -1, Effs)",
    `${effs}\n${pickClear}`,
  ),
  foldVariantValue(
    "quint-match",
    'LET __QUINT_LAMBDA2(g, e) == (CASE VariantTag(e) = "ClearX" -> LET __QUINT_LAMBDA0(v_1) == v_1 IN __QUINT_LAMBDA0((VariantGetUnsafe("ClearX", e))) [] VariantTag(e) = "StoreX" -> LET __QUINT_LAMBDA1(id__2) == g IN __QUINT_LAMBDA1((VariantGetUnsafe("StoreX", e)))) IN ApaFoldSet(__QUINT_LAMBDA2, -1, Effs)',
    effs,
  ),
  foldVariantValue(
    "quint-default-arm",
    `LET ${quintArms("v_1")} IN ApaFoldSet(L2, -1, Effs)`,
    effs,
  ),
  foldVariantValue(
    "quint-arm-if",
    `LET ${quintArms("IF v_1 > 0 THEN v_1 ELSE g")} IN ApaFoldSet(L2, -1, {Variant("ClearX", 7), Variant("StoreX", 3), Variant("ClearX", -9)})`,
    "",
  ),
  pickRecord('<<"Alpha", "Beta">>', "pick-record"),
  pickRecord('<<"Beta", "Alpha">>', "pick-record-reversed"),
  pickString('<<"Alpha", "Beta">>', "pick-string"),
  pickString('<<"Beta", "Alpha">>', "pick-string-reversed"),
  equalLeaf("", "equal-leaf"),
  equalLeaf('Intern == <<"StoreX", "ClearX">>\n', "equal-leaf-reversed"),
  firstWins("", "first-wins"),
  firstWins('Intern == <<"StoreX", "ClearX">>\n', "first-wins-reversed"),
  foldVariantValue(
    "other-changes",
    `ApaFoldSet(Pick, -1, ${clearStore})`,
    'Pick(g, e) == CASE VariantTag(e) = "ClearX" -> VariantGetUnsafe("ClearX", e) [] OTHER -> g + 1',
  ),
  foldVariantValue(
    "reads-acc",
    'ApaFoldSet(Cnt, 0, {Variant("A", 1), Variant("B", 2), Variant("A", 3)})',
    'Cnt(a, e) == IF VariantTag(e) = "A" THEN a + 1 ELSE a',
  ),
  foldVariantValue(
    "last",
    'ApaFoldSet(Last, Variant("A", 0), {Variant("ClearX", 7), Variant("ClearX", 9)})',
    "Last(a, e) == e",
  ),
  errorPick("", "error"),
  errorPick('Intern == <<"Zed">>\n', "error-zed-first"),
];
const selectorRm =
  'Rm == {[tag |-> "ClearX", value |-> 7], [tag |-> "StoreX", value |-> 3], [tag |-> "ClearX", value |-> 9]}';
const selectorRs = "Rs == {[s |-> 1, p |-> 3], [s |-> 2, p |-> 7]}";
const selectorClear = 'Op(a, b) == IF b.tag = "ClearX" THEN b.value ELSE a';
export const foldSelectorControls = (): readonly Input[] => [
  foldValue(
    "selector-record-pick-one",
    'ApaFoldSet(Op, -1, {[tag |-> "ClearX", value |-> 7], [tag |-> "StoreX", value |-> 3]})',
    selectorClear,
  ),
  foldValue(
    "selector-record-pick-many",
    "ApaFoldSet(Op, -1, Rm)",
    `${selectorRm}\n${selectorClear}`,
  ),
  foldValue(
    "selector-record-pick-record",
    'ApaFoldSet(Op, [tag |-> "Alpha", value |-> 0], {[tag |-> "Write", value |-> [tag |-> "Alpha", value |-> 1]], [tag |-> "Write", value |-> [tag |-> "Beta", value |-> 1]], [tag |-> "Other", value |-> [tag |-> "Alpha", value |-> 5]]})',
    'Op(a, b) == IF b.tag = "Write" THEN b.value ELSE a',
  ),
  foldValue(
    "selector-tuples",
    'ApaFoldSet(Op, -1, {<<1, 5>>, <<2, 6>>, <<3, "x">>})',
    "Op(a, b) == IF b[1] < 3 THEN b[2] ELSE a",
  ),
  foldValue(
    "selector-record-quint-arms",
    'LET L2(g, e) == CASE e.tag = "ClearX" -> LET L0(v_1) == IF v_1 > 0 THEN v_1 ELSE g IN L0((e.value)) [] OTHER -> (LET L1(id__2) == g IN L1({})) IN ApaFoldSet(L2, -1, {[tag |-> "ClearX", value |-> 7], [tag |-> "StoreX", value |-> 3], [tag |-> "ClearX", value |-> -9]})',
    "",
  ),
  foldValue(
    "selector-record-forward",
    "ApaFoldSet(Op, -1, Rm)",
    `${selectorRm}\nInner(a, b) == IF b.tag = "ClearX" THEN b.value ELSE a\nOp(a, b) == Inner(a, b)`,
  ),
  foldValue(
    "selector-record-ignored-operand",
    "ApaFoldSet(Op, -1, Rs)",
    `${selectorRs}\nK(u, w) == w\nOp(acc, el) == IF el.s = 1 THEN K(acc, el.p) ELSE acc`,
  ),
  foldValue(
    "selector-record-alias-plus",
    "ApaFoldSet(Op, -1, Rs)",
    `${selectorRs}\nOp(acc, el) == LET k == acc + 1 IN IF el.s = 1 THEN el.p ELSE k`,
  ),
  foldValue(
    "selector-record-index-mismatch",
    "ApaFoldSet(Op, -1, Rs)",
    `${selectorRs}\nK(u, w) == w\nOp(acc, el) == IF el.s = 1 THEN el.p ELSE K(acc, el.p + 100)`,
  ),
  foldValue(
    "selector-record-two-keys-p",
    "ApaFoldSet(Op, -1, {[s |-> 1, p |-> 1, q |-> 2], [s |-> 1, p |-> 2, q |-> 1], [s |-> 0, p |-> 0, q |-> 0]})",
    "Order == <<[p |-> 0], [q |-> 0]>>\nOp(acc, el) == IF el.s = 1 THEN el.p ELSE acc",
  ),
  foldValue(
    "selector-record-two-keys-q",
    "ApaFoldSet(Op, -1, {[s |-> 1, p |-> 1, q |-> 2], [s |-> 1, p |-> 2, q |-> 1], [s |-> 0, p |-> 0, q |-> 0]})",
    "Order == <<[q |-> 0], [p |-> 0]>>\nOp(acc, el) == IF el.s = 1 THEN el.p ELSE acc",
  ),
];
export const foldRejections = (): readonly Input[] => [
  ...(
    [
      ["lambda", "ApaFoldSet(LAMBDA a, b: a + b, 0, {1})", ""],
      ["arity", "ApaFoldSet(Op, 0, {1})", "Op(a) == a"],
      ["higher-arity", "ApaFoldSet(Op, 0, {1})", "Op(a, b, c) == a"],
      [
        "operator-parameter",
        "Higher(Op)",
        "Op(a, b) == a + b\nHigher(F(_, _)) == ApaFoldSet(F, 0, {1})",
      ],
      ["higher-order-body", "ApaFoldSet(Op, 0, {1})", "Op(F(_), b) == b"],
      [
        "recursive",
        "ApaFoldSet(Op, 0, {1})",
        "RECURSIVE Op(_, _)\nOp(a, b) == IF b = 0 THEN a ELSE Op(a, b - 1)",
      ],
      [
        "mutual-recursion",
        "ApaFoldSet(Op, 0, {1})",
        "Op(a, b) == Other(a, b)\nOther(a, b) == Op(a, b)",
      ],
      ["unknown", "ApaFoldSet(Missing, 0, {1})", ""],
      ["value-argument", "ApaFoldSet(1, 0, {1})", ""],
      ["other-apalache", "Guess({1})", ""],
    ] as const
  ).map(([name, expression, definitions]) =>
    foldValue(`reject-${name}`, expression, definitions),
  ),
  {
    ...foldValue(
      "reject-no-extends",
      "ApaFoldSet(Op, 0, {1})",
      "Op(a, b) == a + b",
    ),
    source:
      "---- MODULE Differential ----\nVARIABLE x\nOp(a, b) == a\nInit == x = ApaFoldSet(Op, 0, {1})\nNext == UNCHANGED x\n====",
    config: "INIT Init\nNEXT Next",
  },
];
export const functionOrderCases = (): readonly Input[] => [
  {
    ...value("function-equality-entry-error", "F = G"),
    goldenFrontendParity: true,
    source:
      "---- MODULE Differential ----\nEXTENDS Integers\nVARIABLE x\nF == [i \\in {0, 2} |-> TRUE]\nG == [i \\in {0, 3} |-> 0]\nInit == x = (F = G)\nNext == UNCHANGED x\nProp == x # x\n====",
  },
  {
    ...value("function-initial-choice", "0"),
    goldenFrontendParity: true,
    source:
      "---- MODULE Differential ----\nEXTENDS Integers\nVARIABLE x\nInit == x \\in {[i \\in {0, 2} |-> 9], [i \\in {0, 3} |-> 0]}\nNext == UNCHANGED x\nProp == x # x\n====",
  },
  ...(
    [
      [
        "function-quantifier-order",
        "\\A f \\in {[i \\in {0, 2} |-> 9], [i \\in {0, 3} |-> 0]}: IF f[0] = 0 THEN FALSE ELSE Head(<<>>) = 0",
      ],
      [
        "function-comparison-error",
        "Cardinality({[i \\in {0, 2} |-> TRUE], [i \\in {0, 3} |-> 0]})",
      ],
      [
        "function-set-equality",
        "{[i \\in {0, 2} |-> 9], [i \\in {0, 3} |-> 0]} = {[i \\in {0, 3} |-> 0], [i \\in {0, 2} |-> 9]}",
      ],
      [
        "function-set-membership",
        "[i \\in {0, 3} |-> 0] \\in {[i \\in {0, 2} |-> 9], [i \\in {0, 3} |-> 0]}",
      ],
    ] as const
  ).map(([name, expression]) => ({
    ...value(name, expression),
    goldenFrontendParity: true as const,
  })),
];
export const boundaries = (): readonly Input[] => [
  ...foldCases(),
  ...functionOrderCases(),
  ...["<<>>", "<<7>>", "<<7,8,9>>"].flatMap((sequence, size) =>
    [
      [-1, -1],
      [0, -1],
      [0, 0],
      [1, 0],
      [1, 1],
      [1, 3],
      [2, 1],
      [3, 4],
    ].map(([from, to], index) =>
      value(`subseq-${size}-${index}`, `SubSeq(${sequence},${from},${to})`),
    ),
  ),
  ...["TRUE", "FALSE", '"a"', "-1", "0", "1"].flatMap((entry, index) =>
    ["1..0", "0..0", "-1..1", "{}"].map((domain, range) =>
      value(`membership-${index}-${range}`, `${entry} \\in (${domain})`),
    ),
  ),
  ...(
    [
      ["subset-short-circuit", "{{}, {TRUE}} \\subseteq {{0}}"],
      ["subset-short-circuit-negated", "~({{}, {TRUE}} \\subseteq {{0}})"],
      ["subset-empty", "{} \\subseteq 0"],
      ["cap-empty", "{} \\cap 0"],
      ["difference-empty", "{} \\ 0"],
      ["function-empty-range-error", "<<>> \\in [{} -> Head(<<>>)]"],
      ["function-domain-range-error", "<<1>> \\in [2..3 -> Head(<<>>)]"],
      ["record-domain-range-error", "[a |-> 1] \\in [b: Head(<<>>)]"],
      ["record-later-field-error", "[a |-> 1] \\in [a: {}, b: Head(<<>>)]"],
      ["nested-seq-membership", "[a |-> <<0,1>>] \\in [a: Seq(0..1)]"],
      [
        "nested-function-membership",
        "[a |-> <<0,1>>] \\in [a: [1..2 -> 0..1]]",
      ],
      ["empty-seq-range", "<<>> \\in Seq({})"],
      ["seq-range-error", "<<>> \\in Seq(Head(<<>>))"],
      ["record-domain-mismatch", "[a |-> TRUE] \\in [b: {0}]"],
      ["function-domain-mismatch", "<<TRUE>> \\in [2..3 -> 0..1]"],
      ["record-equality-domain", "[a |-> TRUE] = [b |-> 1]"],
      [
        "record-equality-short-circuit",
        "[a |-> 0, b |-> TRUE] = [a |-> 1, b |-> 0]",
      ],
      ["except-missing-field", "[ [a |-> 0] EXCEPT !.b = Head(<<>>) ]"],
      [
        "except-nested-old",
        "[ <<[a |-> 0]>> EXCEPT ![1].a = @+1, ![1].a = @+1 ]",
      ],
      ["string-len-empty", 'Len("")'],
      ["string-len-ascii", 'Len("abc")'],
      ["string-len-supplementary", 'Len("😀")'],
      ["string-tail", 'Tail("abc")'],
      ["string-tail-prefix", 'Tail("a😀")'],
      ["string-tail-empty", 'Tail("")'],
      ["string-head-error", 'Head("abc")'],
      ["string-append-error", 'Append("abc","d")'],
      ["string-concat", '"ab" \\o "cd"'],
      ["string-subseq", 'SubSeq("abc",2,3)'],
      ["string-subseq-empty", 'SubSeq("abc",2,1)'],
      ["empty-quantifier", "\\A n \\in {}: Head(<<>>)"],
      ["empty-existential", "\\E n \\in {}: Head(<<>>)"],
      [
        "quantifier-short-circuit",
        "\\E n \\in 0..1: IF n = 0 THEN TRUE ELSE Head(<<>>)",
      ],
    ] as const
  ).map(([name, expression]) => value(name, expression)),
  {
    name: "case-first-true",
    goldenFrontendParity: true,
    family: "graph",
    source:
      "---- MODULE Differential ----\nEXTENDS Naturals\nVARIABLE x\nInit == x = CASE FALSE -> 5 [] TRUE -> 0 [] TRUE -> 9\nNext == CASE x = 0 -> x' = 1 [] x = 1 -> x' = 2 [] TRUE -> UNCHANGED x [] TRUE -> x' = 9\nSafe == x < 3\n====",
    config: "INIT Init\nNEXT Next\nINVARIANT Safe",
  },
  {
    name: "case-expression-no-match",
    goldenFrontendParity: true,
    family: "control",
    source:
      "---- MODULE Differential ----\nVARIABLE x\nInit == x = CASE FALSE -> 1 [] FALSE -> 2\nNext == UNCHANGED x\n====",
    config: "INIT Init\nNEXT Next",
  },
  {
    name: "case-action-no-match",
    goldenFrontendParity: true,
    family: "control",
    source:
      "---- MODULE Differential ----\nVARIABLE x\nInit == x = 0\nNext == CASE x = 5 -> x' = 1 [] x = 6 -> x' = 2\n====",
    config: "INIT Init\nNEXT Next",
  },
  {
    name: "case-unevaluated-branch",
    goldenFrontendParity: true,
    family: "control",
    source:
      "---- MODULE Differential ----\nVARIABLE x\nInit == x = IF TRUE THEN 0 ELSE CASE FALSE -> 1\nNext == UNCHANGED x\n====",
    config: "INIT Init\nNEXT Next",
  },
  {
    name: "case-invariant-empty-init",
    goldenFrontendParity: true,
    family: "control",
    source:
      "---- MODULE Differential ----\nVARIABLE x\nInit == x \\in {}\nNext == UNCHANGED x\nInv == CASE FALSE -> TRUE\n====",
    config: "INIT Init\nNEXT Next\nINVARIANT Inv",
  },
  ...(
    [
      ["case-action-other", "CASE FALSE -> x' = 9 [] OTHER -> UNCHANGED x"],
      [
        "case-action-short-circuit",
        "CASE TRUE -> UNCHANGED x [] (Head(<<>>) = 0) -> x' = 9",
      ],
      [
        "case-action-unevaluated-branch",
        "IF TRUE THEN UNCHANGED x ELSE CASE FALSE -> x' = 9",
      ],
    ] as const
  ).map(([name, next]): Input => ({
    name,
    goldenFrontendParity: true,
    family: "control",
    source: `---- MODULE Differential ----\nEXTENDS Sequences\nVARIABLE x\nInit == x = 0\nNext == ${next}\n====`,
    config: "INIT Init\nNEXT Next",
  })),
  {
    name: "positive-control",
    family: "control",
    source:
      "---- MODULE Differential ----\nVARIABLE x\nInit == x = TRUE\nNext == UNCHANGED x\nProp == x\n====",
    config: "INIT Init\nNEXT Next\nINVARIANT Prop",
  },
  {
    name: "error-control",
    family: "control",
    source:
      "---- MODULE Differential ----\nEXTENDS Sequences\nVARIABLE x\nInit == x = Head(<<>>)\nNext == UNCHANGED x\n====",
    config: "INIT Init\nNEXT Next",
  },
];
export const graphs = (seed: number): readonly Input[] => {
  let state = seed;
  const pick = (maximum: number) => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return state % maximum;
  };
  return Array.from({ length: 32 }, (_, index) => {
    const nodes = 2 + pick(3);
    const edges = [
      [0, 1],
      ...Array.from({ length: pick(nodes * 2) + 1 }, () => [
        pick(nodes),
        pick(nodes),
      ]),
    ];
    const actions = edges
      .map(([from, to], edge) => `A${edge} == x = ${from} /\\ x' = ${to}`)
      .join("\n");
    const target = pick(nodes);
    const predicates = [
      `[](x < ${nodes})`,
      `<>(x = ${target})`,
      `[]<>(x = ${target})`,
      `<>[](x = ${target})`,
      `(x = 0) ~> (x = ${target})`,
      `<>[](x = 0) \\/ <>[](x = ${target})`,
      `~([]<>(x = ${target}))`,
      `([]<>(x = 0)) /\\ ([]<>(x = ${target}))`,
    ];
    const fairness = [
      "",
      " /\\ WF_x(Next)",
      " /\\ SF_x(A0)",
      " /\\ WF_x(Next) /\\ SF_x(A0)",
    ][Math.floor(index / 8)];
    return {
      name: `graph-${seed.toString(16)}-${index}`,
      family: "graph",
      seed,
      source: `---- MODULE Differential ----\nEXTENDS Naturals\nVARIABLE x\nInit == x \\in ${index % 3 === 0 ? "{0,1}" : "{0}"}\n${actions}\nNext == ${edges.map((_, edge) => `A${edge}`).join(" \\/ ")}\nSpec == Init /\\ [][Next]_x${fairness}\nProp == ${predicates[index % 8]}\n====`,
      config: `SPECIFICATION Spec\nPROPERTY Prop\nCHECK_DEADLOCK ${index % 2 === 0 ? "FALSE" : "TRUE"}`,
    };
  });
};
export const corpus = (
  phase: "development" | "confirmation",
): readonly Input[] => [
  ...(phase === "development" ? boundaries() : []),
  ...graphs(seeds[phase]),
];
