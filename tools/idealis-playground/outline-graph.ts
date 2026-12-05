// Builds a layered dependency graph from a ralloy outline and lint result:
// commands (with the assertion each one checks) → preds/funs, placed right of
// their callers → signatures. Pure data; the DOM view is outline-view.ts.

export type References = {
  readonly signatures: readonly string[];
  readonly fields: readonly string[];
  readonly predicates: readonly string[];
};
export type Outline = {
  readonly signatures: readonly {
    readonly name: string;
    /** The opened module that declares it; absent for the model's own. */
    readonly module?: string;
    readonly multiplicity: string;
    readonly abstract: boolean;
    readonly parent: {
      readonly relation: string;
      readonly name: string;
      /** `in A + B`: the parents after the first. */
      readonly others?: readonly string[];
    } | null;
  }[];
  readonly fields: readonly {
    readonly name: string;
    readonly owner: string;
    readonly columns: readonly string[];
    readonly var: boolean;
  }[];
  readonly predicates: readonly {
    readonly name: string;
    readonly function: boolean;
    readonly references: References;
  }[];
  readonly assertions: readonly {
    readonly name: string;
    readonly premise: boolean;
    readonly references: References;
  }[];
  readonly facts: readonly References[];
  readonly commands: readonly {
    readonly label: string;
    readonly kind: "run" | "check";
    readonly target: string | null;
    readonly references: References;
  }[];
};
export type Severity = "suspect" | "warn" | "unknown";
export type Finding = {
  readonly rule: string;
  readonly severity: Severity;
  readonly subject: string;
  readonly message: string;
};
export type Lint = {
  readonly findings: readonly Finding[];
  readonly stats: { readonly work: number };
};

export type NodeKind =
  | "command"
  | "assertion"
  | "predicate"
  | "function"
  | "signature";
export type GraphNode = {
  readonly id: string;
  readonly kind: NodeKind;
  readonly label: string;
  layer: number;
  readonly commandKind?: "run" | "check" | undefined;
  readonly assertion?: string | undefined;
  readonly atoms?: number | undefined;
  readonly fields?: readonly string[] | undefined;
  readonly severity?: Severity | undefined;
  readonly findings?: readonly Finding[] | undefined;
};
export type GraphEdge = { readonly from: string; readonly to: string };
export type Graph = {
  readonly nodes: readonly GraphNode[];
  readonly edges: readonly GraphEdge[];
};

const rank: Readonly<Record<Severity, number>> = {
  suspect: 3,
  unknown: 2,
  warn: 1,
};
const worst = (findings: readonly Finding[]): Severity | undefined =>
  findings.reduce<Severity | undefined>(
    (top, f) => (!top || rank[f.severity] > rank[top] ? f.severity : top),
    undefined,
  );

export const buildOutlineGraph = (outline: Outline, lint: Lint): Graph => {
  const findingsOf = (...subjects: string[]) =>
    lint.findings.filter((f) => subjects.includes(f.subject));

  // A `one` signature that extends another is an atom of its parent.
  const parentOf = new Map(
    outline.signatures
      .filter(
        (s) => s.multiplicity === "one" && s.parent?.relation === "extends",
      )
      .map((s) => [s.name, s.parent!.name]),
  );
  const fold = (name: string): string => {
    const seen = new Set<string>();
    while (parentOf.has(name) && !seen.has(name)) {
      seen.add(name);
      name = parentOf.get(name)!;
    }
    return name;
  };
  const owner = new Map(outline.fields.map((f) => [f.name, f.owner]));
  const functions = new Set(
    outline.predicates.filter((p) => p.function).map((p) => p.name),
  );
  const predicateRefs = new Map(
    outline.predicates.map((p) => [p.name, p.references]),
  );
  const assertionRefs = new Map(
    outline.assertions.map((a) => [a.name, a.references]),
  );

  const nodes = new Map<string, GraphNode>();
  const edges = new Map<string, GraphEdge>();
  const add = (node: GraphNode) => {
    if (!nodes.has(node.id)) nodes.set(node.id, node);
    return node.id;
  };
  const link = (from: string, to: string) => {
    if (from !== to) edges.set(`${from}\u0000${to}`, { from, to });
  };

  for (const s of outline.signatures) {
    const name = fold(s.name);
    if (name !== s.name) continue;
    const fields = outline.fields
      .filter((f) => f.owner === name)
      .map((f) => f.name);
    const atoms = outline.signatures.filter(
      (t) => t.name !== name && fold(t.name) === name,
    ).length;
    const findings = findingsOf(name, ...fields);
    add({
      id: `signature:${name}`,
      kind: "signature",
      label: name,
      layer: 0,
      atoms,
      fields,
      findings,
      severity: worst(findings),
    });
  }
  const signatureId = (name: string) => `signature:${fold(name)}`;
  const predicateId = (name: string) =>
    `${functions.has(name) ? "function" : "predicate"}:${name}`;
  for (const p of outline.predicates) {
    add({
      id: predicateId(p.name),
      kind: functions.has(p.name) ? "function" : "predicate",
      label: p.name,
      layer: 1,
    });
  }
  const linkReferences = (from: string, refs: References) => {
    refs.predicates.forEach((p) => link(from, predicateId(p)));
    refs.signatures.forEach(
      (s) => nodes.has(signatureId(s)) && link(from, signatureId(s)),
    );
    refs.fields.forEach((f) => {
      const o = owner.get(f);
      if (o && nodes.has(signatureId(o))) link(from, signatureId(o));
    });
  };

  // An assertion checked by exactly one command shares that command's node.
  const checks = new Map<string, number>();
  for (const c of outline.commands)
    if (c.kind === "check" && c.target)
      checks.set(c.target, (checks.get(c.target) ?? 0) + 1);
  const folded = (name: string) => checks.get(name) === 1;

  for (const c of outline.commands) {
    const assertion =
      c.kind === "check" && c.target && folded(c.target) ? c.target : undefined;
    const findings = findingsOf(c.label, ...(assertion ? [assertion] : []));
    const id = add({
      id: `command:${c.label}`,
      kind: "command",
      commandKind: c.kind,
      // An unlabeled command is named after its target.
      label: /^command-\d+$/.test(c.label) && c.target ? c.target : c.label,
      layer: 0,
      assertion,
      findings,
      severity: worst(findings),
    });
    if (assertion) linkReferences(id, assertionRefs.get(assertion)!);
    else if (c.kind === "check" && c.target) link(id, `assertion:${c.target}`);
    else if (c.kind === "run" && c.target && predicateRefs.has(c.target))
      link(id, predicateId(c.target));
    else linkReferences(id, c.references);
  }
  for (const a of outline.assertions) {
    if (folded(a.name)) continue;
    const findings = findingsOf(a.name);
    linkReferences(
      add({
        id: `assertion:${a.name}`,
        kind: "assertion",
        label: a.name,
        layer: 0,
        findings,
        severity: worst(findings),
      }),
      a.references,
    );
  }
  for (const p of outline.predicates)
    linkReferences(predicateId(p.name), p.references);

  // Columns: commands and assertions first, each pred/fun right of every
  // caller (longest path; recursion does not add columns), signatures last.
  const out = new Map<string, string[]>();
  for (const e of edges.values())
    out.set(e.from, [...(out.get(e.from) ?? []), e.to]);
  const depth = new Map<string, number>();
  const visit = (id: string, layer: number, stack: Set<string>) => {
    if (stack.has(id) || (depth.get(id) ?? 0) >= layer) return;
    depth.set(id, layer);
    stack.add(id);
    for (const next of out.get(id) ?? [])
      if (
        nodes.get(next)?.kind === "predicate" ||
        nodes.get(next)?.kind === "function"
      )
        visit(next, layer + 1, stack);
    stack.delete(id);
  };
  for (const n of nodes.values())
    if (n.kind === "command" || n.kind === "assertion")
      for (const next of out.get(n.id) ?? [])
        if (
          nodes.get(next)?.kind === "predicate" ||
          nodes.get(next)?.kind === "function"
        )
          visit(next, 1, new Set());
  let deepest = 0;
  for (const n of nodes.values())
    if (n.kind === "predicate" || n.kind === "function") {
      n.layer = depth.get(n.id) ?? 1;
      deepest = Math.max(deepest, n.layer);
    }
  for (const n of nodes.values())
    if (n.kind === "signature") n.layer = deepest + 1;

  return { nodes: [...nodes.values()], edges: [...edges.values()] };
};

/** Orders each column by the barycenter of its neighbors, sweeping right and
 *  back several times. Deterministic: ties keep the previous order. */
export const orderLayers = (graph: Graph): GraphNode[][] => {
  const layers: GraphNode[][] = [];
  for (const n of graph.nodes) (layers[n.layer] ??= []).push(n);
  for (let i = 0; i < layers.length; i++) layers[i] ??= [];
  const position = new Map<string, number>();
  const reindex = () =>
    layers.forEach((layer) => layer.forEach((n, i) => position.set(n.id, i)));
  reindex();
  const incoming = new Map<string, string[]>();
  const outgoing = new Map<string, string[]>();
  for (const e of graph.edges) {
    incoming.set(e.to, [...(incoming.get(e.to) ?? []), e.from]);
    outgoing.set(e.from, [...(outgoing.get(e.from) ?? []), e.to]);
  }
  const barycenter = (id: string, neighbors: Map<string, string[]>) => {
    const at = (neighbors.get(id) ?? []).map((n) => position.get(n)!);
    return at.length
      ? at.reduce((a, b) => a + b, 0) / at.length
      : position.get(id)!;
  };
  for (let sweep = 0; sweep < 6; sweep++) {
    const forward = sweep % 2 === 0;
    const indices = layers.map((_, i) => i);
    const order = forward ? indices.slice(1) : indices.reverse().slice(1);
    for (const i of order) {
      const neighbors = forward ? incoming : outgoing;
      layers[i] = (layers[i] ?? [])
        .map(
          (n) => [barycenter(n.id, neighbors), position.get(n.id)!, n] as const,
        )
        .sort((a, b) => a[0] - b[0] || a[1] - b[1])
        .map(([, , n]) => n);
      reindex();
    }
  }
  return layers;
};
