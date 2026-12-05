// Draws an outline graph: one column per layer of buttons, with the edges in
// an SVG behind them. Selecting a node keeps what it depends on and what
// depends on it, and dims the rest.
import { orderLayers, type Graph, type GraphNode } from "./outline-graph.js";

const kindLabel: Readonly<Record<GraphNode["kind"], string>> = {
  command: "command",
  assertion: "assertion",
  predicate: "pred",
  function: "fun",
  signature: "signature",
};

const columnTitle = (
  layer: readonly GraphNode[],
  index: number,
  first: number,
) => {
  const kind = layer[0]?.kind;
  if (kind === "command" || kind === "assertion") return "Commands";
  if (kind === "signature") return "Signatures";
  return index === first
    ? "Preds and funs"
    : `Called at depth ${index - first + 1}`;
};

const ruleName = (rule: string) => rule.replaceAll("-", " ");

/** Lets an identifier wrap only at word boundaries (camelCase, `_`, `/`). */
const identifier = (text: string) => {
  const span = document.createElement("span");
  const parts = text.split(/(?<=[a-z0-9])(?=[A-Z])|(?<=[_/])/);
  parts.forEach((part, i) => {
    if (i) span.append(document.createElement("wbr"));
    span.append(part);
  });
  return span;
};

const describeNode = (node: GraphNode) =>
  [
    `${kindLabel[node.kind]} ${node.label}`,
    node.commandKind ? node.commandKind : "",
    node.assertion && node.assertion !== node.label
      ? `checks ${node.assertion}`
      : "",
    node.atoms ? `${node.atoms} one sig atoms` : "",
    node.fields?.length ? `fields ${node.fields.join(", ")}` : "",
    ...(node.findings ?? []).map((f) => `${f.severity}: ${ruleName(f.rule)}`),
  ]
    .filter(Boolean)
    .join(". ");

const card = (node: GraphNode) => {
  const button = document.createElement("button");
  button.type = "button";
  button.className = `outline-node kind-${node.kind}`;
  if (node.severity) button.classList.add(`severity-${node.severity}`);
  button.dataset.id = node.id;
  button.setAttribute("aria-pressed", "false");
  button.setAttribute("aria-label", describeNode(node));
  const name = document.createElement("span");
  name.className = "outline-name";
  name.append(identifier(node.label));
  button.append(name);
  const meta: string[] = [];
  if (node.commandKind) meta.push(node.commandKind);
  if (node.assertion && node.assertion !== node.label)
    meta.push(`checks ${node.assertion}`);
  if (node.kind === "assertion") meta.push("not checked");
  if (node.atoms) meta.push(`one sig ×${node.atoms}`);
  if (meta.length) {
    const line = document.createElement("span");
    line.className = "outline-meta";
    line.textContent = meta.join(" · ");
    button.append(line);
  }
  if (node.fields?.length) {
    const list = document.createElement("ul");
    list.className = "outline-fields";
    for (const field of node.fields) {
      const item = document.createElement("li");
      item.append(identifier(field));
      if (node.findings?.some((f) => f.subject === field))
        item.className = "unused";
      list.append(item);
    }
    button.append(list);
  }
  for (const finding of node.findings ?? []) {
    const tag = document.createElement("span");
    tag.className = `outline-tag severity-${finding.severity}`;
    tag.textContent = ruleName(finding.rule);
    tag.title = finding.message;
    button.append(tag);
  }
  return button;
};

export const renderOutlineGraph = (graph: Graph) => {
  const layers = orderLayers(graph);
  const firstCall = layers.findIndex((layer) =>
    layer.some((n) => n.kind === "predicate" || n.kind === "function"),
  );
  const region = document.createElement("div");
  region.className = "outline-graph";
  region.tabIndex = 0;
  region.setAttribute("role", "region");
  region.setAttribute("aria-label", "Dependency graph");
  const canvas = document.createElement("div");
  canvas.className = "outline-canvas";
  // Columns shrink to fit the pane down to 7rem; below that the region scrolls.
  canvas.style.gridTemplateColumns = `repeat(${layers.length}, minmax(7rem, 13rem))`;
  canvas.style.minWidth = `${layers.length * 7 + (layers.length - 1) * 1.5 + 1.5}rem`;
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("aria-hidden", "true");
  canvas.append(svg);
  const buttons = new Map<string, HTMLButtonElement>();
  layers.forEach((layer, index) => {
    if (!layer.length) return;
    const column = document.createElement("div");
    column.className = "outline-column";
    column.style.gridColumn = String(index + 1);
    const title = document.createElement("h3");
    title.textContent = columnTitle(layer, index, firstCall);
    column.append(title);
    for (const node of layer) {
      const button = card(node);
      buttons.set(node.id, button);
      column.append(button);
    }
    canvas.append(column);
  });
  region.append(canvas);

  const layerOf = new Map(graph.nodes.map((n) => [n.id, n.layer]));
  let pinned: string | undefined;
  const related = (id: string) => {
    const seen = new Set([id]);
    for (const forward of [true, false]) {
      const stack = [id];
      while (stack.length) {
        const current = stack.pop()!;
        for (const e of graph.edges) {
          const [from, to] = forward ? [e.from, e.to] : [e.to, e.from];
          if (from === current && !seen.has(to)) {
            seen.add(to);
            stack.push(to);
          }
        }
      }
    }
    return seen;
  };
  const highlight = () => {
    const keep = pinned ? related(pinned) : undefined;
    canvas.classList.toggle("focused", !!keep);
    for (const [id, button] of buttons) {
      button.classList.toggle("related", !!keep?.has(id));
      button.setAttribute("aria-pressed", String(id === pinned));
    }
    svg.querySelectorAll("path").forEach((path, i) => {
      const edge = graph.edges[i];
      path.classList.toggle(
        "related",
        !!edge && !!keep?.has(edge.from) && !!keep.has(edge.to),
      );
    });
  };
  const draw = () => {
    const box = canvas.getBoundingClientRect();
    svg.setAttribute("viewBox", `0 0 ${box.width} ${box.height}`);
    svg.replaceChildren(
      ...graph.edges.map(({ from, to }) => {
        const a = buttons.get(from)!.getBoundingClientRect();
        const b = buttons.get(to)!.getBoundingClientRect();
        const x1 = a.right - box.left;
        const y1 = a.top + a.height / 2 - box.top;
        const x2 = b.left - box.left;
        const y2 = b.top + b.height / 2 - box.top;
        const dx = Math.max(16, (x2 - x1) / 2);
        const path = document.createElementNS(
          "http://www.w3.org/2000/svg",
          "path",
        );
        path.setAttribute(
          "d",
          `M${x1} ${y1}C${x1 + dx} ${y1} ${x2 - dx} ${y2} ${x2} ${y2}`,
        );
        // An edge that skips a column crosses the drawing; draw it lighter.
        if ((layerOf.get(to) ?? 0) - (layerOf.get(from) ?? 0) > 1)
          path.classList.add("long");
        return path;
      }),
    );
    highlight();
  };
  for (const [id, button] of buttons)
    button.addEventListener("click", () => {
      pinned = pinned === id ? undefined : id;
      highlight();
    });
  new ResizeObserver(draw).observe(canvas);
  return region;
};
