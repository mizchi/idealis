import type { PlaygroundRequest, PlaygroundResult } from "./engine.js";
import {
  exampleGroups,
  examples,
  type Example,
  type Mode,
  type RtlaMode,
} from "./examples.js";
import { renderResult } from "./result.js";

const element = <T extends HTMLElement>(id: string) => {
  const node = document.getElementById(id);
  if (!node) throw new Error(`Missing playground element ${id}`);
  return node as T;
};

const form = element<HTMLFormElement>("workspace");
const rtlaButton = element<HTMLButtonElement>("rtla");
const ralloyButton = element<HTMLButtonElement>("ralloy");
const parserKind = element<HTMLSelectElement>("parser-kind");
const examplePicker = element<HTMLSelectElement>("example-picker");
const exampleGuide = element("example-guide");
const alloyAction = element<HTMLSelectElement>("alloy-action");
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

const selectedExamples: Record<Mode, Example> = {
  check: examples.check[0],
  module: examples.module[0],
  expression: examples.expression[0],
  config: examples.config[0],
  ralloy: examples.ralloy[0],
};
const drafts: Record<Mode, string> = {
  check: selectedExamples.check.request.source,
  module: selectedExamples.module.request.source,
  expression: selectedExamples.expression.request.source,
  config: selectedExamples.config.request.source,
  ralloy: selectedExamples.ralloy.request.source,
};
const availableExamples = new Map<string, Example>();
for (const { label, entries } of exampleGroups) {
  const group = document.createElement("optgroup");
  group.label = label;
  for (const example of entries) {
    availableExamples.set(example.id, example);
    group.append(new Option(example.title, example.id));
  }
  examplePicker.append(group);
}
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
  examplePicker.disabled = running;
  alloyAction.disabled = maxWork.disabled = running || mode !== "ralloy";
  command.disabled =
    running || mode !== "ralloy" || alloyAction.value === "outline";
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
  if (mode !== "ralloy") parserKind.value = mode;
  examplePicker.value = selectedExamples[mode].id;
  exampleGuide.textContent = selectedExamples[mode].guide;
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
  run.textContent = alloy
    ? alloyAction.value === "outline"
      ? "Outline"
      : "Analyze"
    : check
      ? "Run model"
      : "Parse";
  source.value = drafts[mode];
  show("Ready");
};

const applyExampleSettings = (request: PlaygroundRequest) => {
  if (request.engine === "ralloy") {
    alloyAction.value = request.action ?? "analyze";
    command.value = String(request.command);
    maxWork.value = String(request.maxWork);
  } else if (request.kind === "check") {
    config.value = request.config;
    maxDepth.value = String(request.bounds.maxDepth);
    maxStates.value = String(request.bounds.maxStates);
    checkerWork.value = String(request.bounds.maxWork);
  }
};

const loadExample = (example: Example) => {
  const { request } = example;
  const next = request.engine === "ralloy" ? "ralloy" : request.kind;
  selectedExamples[next] = example;
  drafts[next] = request.source;
  applyExampleSettings(request);
  selectMode(next);
};

rtlaButton.onclick = () => {
  if (mode === "ralloy") selectMode(parserKind.value as RtlaMode);
};
ralloyButton.onclick = () => {
  if (mode !== "ralloy") selectMode("ralloy");
};
parserKind.onchange = () => selectMode(parserKind.value as RtlaMode);
examplePicker.onchange = () => {
  const example = availableExamples.get(examplePicker.value);
  if (example) loadExample(example);
};
source.oninput = () => {
  drafts[mode] = source.value;
  show("Ready");
};
command.oninput = maxWork.oninput = () => show("Ready");
alloyAction.onchange = () => selectMode("ralloy");
config.oninput = bounds.oninput = () => show("Ready");
reset.onclick = () => loadExample(selectedExamples[mode]);
stop.onclick = () => {
  endRun();
  show("Stopped");
  run.focus();
};

const currentRequest = (): PlaygroundRequest => {
  if (mode === "ralloy") {
    return {
      engine: mode,
      action: alloyAction.value === "outline" ? "outline" : "analyze",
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

applyExampleSettings(selectedExamples.ralloy.request);
loadExample(selectedExamples.check);
