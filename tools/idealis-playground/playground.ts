import type {
  ParserKind,
  PlaygroundRequest,
  PlaygroundResult,
} from "./engine.js";

const examples: Record<ParserKind | "ralloy", string> = {
  module: `---- MODULE Counter ----
EXTENDS Naturals
VARIABLE count

Init == count = 0
Next == count' = count + 1
Nonnegative == count >= 0
====
`,
  expression: "∀ i ∈ {1, 2}: i ≤ 2",
  config: "INIT Init\nNEXT Next\nINVARIANT Nonnegative\n",
  ralloy: `sig Node { edge: set Node }

fact { no iden & edge }

pred HasEdge { some edge }
FindEdge: run HasEdge for 2 but exactly 2 Node, 0 Int

assert Acyclic { no iden & ^edge }
FindCycle: check Acyclic for 2 but exactly 2 Node, 0 Int
`,
};

const element = <T extends HTMLElement>(id: string) => {
  const node = document.getElementById(id);
  if (!node) throw new Error(`Missing playground element ${id}`);
  return node as T;
};

const form = element<HTMLFormElement>("workspace");
const rtlaButton = element<HTMLButtonElement>("rtla");
const ralloyButton = element<HTMLButtonElement>("ralloy");
const parserKind = element<HTMLSelectElement>("parser-kind");
const command = element<HTMLInputElement>("command");
const maxWork = element<HTMLInputElement>("max-work");
const source = element<HTMLTextAreaElement>("source");
const run = element<HTMLButtonElement>("run");
const stop = element<HTMLButtonElement>("stop");
const reset = element<HTMLButtonElement>("example");
const output = element<HTMLPreElement>("output");
const status = element<HTMLOutputElement>("status");

const drafts = { ...examples };
let mode: keyof typeof examples = "module";
let activeWorker: Worker | undefined;

const show = (label: string, value?: PlaygroundResult["output"]) => {
  status.value = label;
  output.textContent =
    value === undefined ? "" : JSON.stringify(value, null, 2);
  output.scrollTop = 0;
  output.scrollLeft = 0;
};

const setRunning = (running: boolean) => {
  run.disabled = running;
  source.readOnly = running;
  reset.disabled = running;
  parserKind.disabled = running;
  command.disabled = maxWork.disabled = running || mode !== "ralloy";
  stop.hidden = !running;
};

const endRun = () => {
  activeWorker?.terminate();
  activeWorker = undefined;
  setRunning(false);
};

const selectMode = (next: typeof mode) => {
  mode = next;
  endRun();
  const alloy = mode === "ralloy";
  rtlaButton.setAttribute("aria-pressed", String(!alloy));
  ralloyButton.setAttribute("aria-pressed", String(alloy));
  element("parser-options").hidden = alloy;
  element("alloy-options").hidden = !alloy;
  element("source-label").textContent = alloy
    ? "Alloy source"
    : mode === "config"
      ? "TLC config source"
      : "TLA+ source";
  element("scope").textContent = alloy
    ? "Commands start at index 0. Results are limited to the model’s scope."
    : "Syntax only. Returns a JSON AST or diagnostic.";
  run.textContent = alloy ? "Analyze" : "Parse";
  source.value = drafts[mode];
  show("Ready");
};

rtlaButton.onclick = () => {
  if (mode === "ralloy") selectMode(parserKind.value as ParserKind);
};
ralloyButton.onclick = () => {
  if (mode !== "ralloy") selectMode("ralloy");
};
parserKind.onchange = () => selectMode(parserKind.value as ParserKind);
source.oninput = () => {
  drafts[mode] = source.value;
  show("Ready");
};
command.oninput = maxWork.oninput = () => show("Ready");
reset.onclick = () => {
  source.value = drafts[mode] = examples[mode];
  show("Ready");
};
stop.onclick = () => {
  endRun();
  show("Stopped");
  run.focus();
};

form.onsubmit = (event) => {
  event.preventDefault();
  if (activeWorker) return;
  const request: PlaygroundRequest =
    mode === "ralloy"
      ? {
          engine: mode,
          source: source.value,
          command: command.valueAsNumber,
          maxWork: maxWork.valueAsNumber,
        }
      : { engine: "rtla", kind: mode, source: source.value };
  const worker = new Worker(new URL("./worker.ts", import.meta.url), {
    type: "module",
  });
  activeWorker = worker;
  setRunning(true);
  show("Running…");
  worker.onmessage = ({ data }: MessageEvent<PlaygroundResult>) => {
    if (worker !== activeWorker) return;
    endRun();
    show(data.status, data.output);
  };
  worker.onerror = (event) => {
    if (worker !== activeWorker) return;
    endRun();
    show("error", {
      message: event.message || "Could not start the Wasm worker",
    });
  };
  worker.postMessage(request);
};

selectMode("module");
