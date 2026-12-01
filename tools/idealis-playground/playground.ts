import type {
  ParserKind,
  PlaygroundRequest,
  PlaygroundResult,
} from "./engine.js";
import { renderResult } from "./result.js";

type RtlaMode = ParserKind | "check";
type Mode = RtlaMode | "ralloy";

const counter = `---- MODULE Counter ----
EXTENDS Naturals
VARIABLE count

Init == count = 0
Next == count' = (count + 1) % 4
Nonnegative == count >= 0
BelowThree == count < 3
====
`;
const counterConfig = "INIT Init\nNEXT Next\nINVARIANT BelowThree\n";
const examples: Record<Mode, string> = {
  check: counter,
  module: counter,
  expression: "∀ i ∈ {1, 2}: i ≤ 2",
  config: counterConfig,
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
const config = element<HTMLTextAreaElement>("config-source");
const bounds = element<HTMLFieldSetElement>("checker-bounds");
const maxDepth = element<HTMLInputElement>("max-depth");
const maxStates = element<HTMLInputElement>("max-states");
const checkerWork = element<HTMLInputElement>("checker-work");
const run = element<HTMLButtonElement>("run");
const stop = element<HTMLButtonElement>("stop");
const reset = element<HTMLButtonElement>("example");
const output = element<HTMLPreElement>("output");
const report = element("result-report");
const rawResult = element<HTMLDetailsElement>("raw-result");
const emptyResult = element<HTMLParagraphElement>("result-empty");
const resultJump = element<HTMLAnchorElement>("result-jump");
const status = element<HTMLOutputElement>("status");

const drafts = { ...examples };
let mode: Mode = "check";
let activeWorker: Worker | undefined;

const show = (label: string, result?: PlaygroundResult) => {
  status.dataset.state = label;
  emptyResult.hidden = result !== undefined || label === "Running…";
  report.hidden = result === undefined;
  rawResult.hidden = result === undefined;
  resultJump.hidden = result === undefined;
  rawResult.open = false;
  status.value = result ? renderResult(report, result) : label;
  if (!result) report.replaceChildren();
  output.textContent = result ? JSON.stringify(result.output, null, 2) : "";
  output.scrollTop = 0;
  output.scrollLeft = 0;
};

const setRunning = (running: boolean) => {
  run.disabled = running;
  source.readOnly = running;
  config.readOnly = running;
  reset.disabled = running;
  parserKind.disabled = running;
  command.disabled = maxWork.disabled = running || mode !== "ralloy";
  bounds.disabled = running || mode !== "check";
  stop.hidden = !running;
};

const endRun = () => {
  activeWorker?.terminate();
  activeWorker = undefined;
  setRunning(false);
};

const selectMode = (next: Mode) => {
  mode = next;
  endRun();
  const alloy = mode === "ralloy";
  const check = mode === "check";
  form.dataset.mode = mode;
  rtlaButton.setAttribute("aria-pressed", String(!alloy));
  ralloyButton.setAttribute("aria-pressed", String(alloy));
  element("parser-options").hidden = alloy;
  element("alloy-options").hidden = !alloy;
  element("checker-options").hidden = !check;
  element("source-label").textContent = alloy
    ? "Alloy source"
    : mode === "config"
      ? "TLC config source"
      : "TLA+ source";
  element("scope").textContent = alloy
    ? "Commands start at index 0. Results are limited to the model’s scope."
    : check
      ? "Checks the supported finite TLA+ fragment."
      : "Syntax only. Returns a JSON AST or diagnostic.";
  run.textContent = alloy ? "Analyze" : check ? "Run model" : "Parse";
  source.value = drafts[mode];
  show("Ready");
};

rtlaButton.onclick = () => {
  if (mode === "ralloy") selectMode(parserKind.value as RtlaMode);
};
ralloyButton.onclick = () => {
  if (mode !== "ralloy") selectMode("ralloy");
};
parserKind.onchange = () => selectMode(parserKind.value as RtlaMode);
source.oninput = () => {
  drafts[mode] = source.value;
  show("Ready");
};
command.oninput = maxWork.oninput = () => show("Ready");
config.oninput = bounds.oninput = () => show("Ready");
reset.onclick = () => {
  source.value = drafts[mode] = examples[mode];
  if (mode === "check") {
    config.value = counterConfig;
    maxDepth.value = maxDepth.defaultValue;
    maxStates.value = maxStates.defaultValue;
    checkerWork.value = checkerWork.defaultValue;
  }
  show("Ready");
};
stop.onclick = () => {
  endRun();
  show("Stopped");
  run.focus();
};

const currentRequest = (): PlaygroundRequest => {
  if (mode === "ralloy") {
    return {
      engine: mode,
      source: source.value,
      command: command.valueAsNumber,
      maxWork: maxWork.valueAsNumber,
    };
  }
  if (mode === "check") {
    return {
      engine: "rtla",
      kind: mode,
      source: source.value,
      config: config.value,
      bounds: {
        maxDepth: maxDepth.valueAsNumber,
        maxStates: maxStates.valueAsNumber,
        maxWork: checkerWork.valueAsNumber,
      },
    };
  }
  return { engine: "rtla", kind: mode, source: source.value };
};

form.onsubmit = (event) => {
  event.preventDefault();
  if (activeWorker) return;
  const request = currentRequest();
  const worker = new Worker(new URL("./worker.ts", import.meta.url), {
    type: "module",
  });
  activeWorker = worker;
  setRunning(true);
  show("Running…");
  worker.onmessage = ({ data }: MessageEvent<PlaygroundResult>) => {
    if (worker !== activeWorker) return;
    endRun();
    show(data.status, data);
  };
  worker.onerror = (event) => {
    if (worker !== activeWorker) return;
    endRun();
    show("error", {
      kind: "error",
      status: "error",
      output: { message: event.message || "Could not start the Wasm worker" },
    });
  };
  worker.postMessage(request);
};

config.value = counterConfig;
selectMode("check");
