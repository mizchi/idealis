import type {
  SafetyBounds,
  SafetyResult,
} from "../../packages/idealis/src/contracts.js";
import { PortableCoreError } from "../../packages/idealis/src/portable-value.js";
import { createPortableWasm } from "../../packages/idealis/src/portable-wasm.js";
import { checkSafety } from "../../packages/idealis/src/safety.js";
import { compileTlaSource } from "../../packages/idealis/src/tla-source.js";
import { isRecord } from "../../packages/idealis/src/trace.js";
import type { Lint, Outline } from "./outline-graph.js";

export type Engine = "rtla" | "ralloy";
export type ParserKind = "module" | "expression" | "config";

type ParseOrAlloyRequest =
  | {
      readonly engine: "rtla";
      readonly kind: ParserKind;
      readonly source: string;
    }
  | {
      readonly engine: "ralloy";
      /** `analyze` runs one command; `outline` lists declarations and lints
       *  the model (each premise analyzed with up to `maxWork`). */
      readonly action?: "analyze" | "outline";
      readonly source: string;
      readonly command: number;
      readonly maxWork: number;
    };

export type TlaCheckRequest = {
  readonly engine: "rtla";
  readonly kind: "check";
  readonly source: string;
  readonly config: string;
  readonly bounds: SafetyBounds;
};

export type PlaygroundRequest = ParseOrAlloyRequest | TlaCheckRequest;

export type PlaygroundResult =
  | {
      readonly kind: "check";
      readonly status: SafetyResult["status"];
      readonly output: SafetyResult;
      readonly variables: readonly string[];
    }
  | {
      readonly kind: "alloy-outline";
      /** The most severe finding, or `clean`. */
      readonly status: "suspect" | "unknown" | "warn" | "clean";
      readonly output: { readonly outline: Outline; readonly lint: Lint };
    }
  | {
      readonly kind: ParserKind | "alloy" | "error";
      readonly status: string;
      readonly output: Readonly<Record<string, unknown>>;
    };

const alloyStatuses = new Set([
  "instance",
  "counterexample",
  "no-instance",
  "no-counterexample",
  "unknown",
]);

const readError = (response: unknown): PlaygroundResult | undefined =>
  isRecord(response) &&
  response.kind === "error" &&
  isRecord(response.error) &&
  typeof response.error.kind === "string" &&
  typeof response.error.message === "string"
    ? { kind: "error", status: response.error.kind, output: response.error }
    : undefined;

const readOutline = (outline: unknown, lint: unknown): PlaygroundResult => {
  const failed = readError(outline) ?? readError(lint);
  if (failed) return failed;
  if (
    isRecord(outline) &&
    outline.kind === "outline" &&
    isRecord(outline.result) &&
    isRecord(lint) &&
    lint.kind === "lint" &&
    isRecord(lint.result) &&
    Array.isArray(lint.result.findings)
  ) {
    const result = lint.result as Lint;
    const severities = new Set(result.findings.map((f) => f.severity));
    const status = severities.has("suspect")
      ? "suspect"
      : severities.has("unknown")
        ? "unknown"
        : severities.has("warn")
          ? "warn"
          : "clean";
    return {
      kind: "alloy-outline",
      status,
      output: { outline: outline.result as Outline, lint: result },
    };
  }
  throw new Error("Unexpected ralloy Wasm response");
};

const readResult = (
  request: ParseOrAlloyRequest,
  response: unknown,
): PlaygroundResult => {
  if (isRecord(response)) {
    const failed = readError(response);
    if (failed) return failed;
    if (request.engine === "rtla" && response.kind === request.kind) {
      const output = response[request.kind];
      if (isRecord(output))
        return { kind: request.kind, status: "parsed", output };
    }
    if (request.engine === "ralloy" && response.kind === "analysis") {
      const output = response.result;
      if (
        isRecord(output) &&
        typeof output.status === "string" &&
        alloyStatuses.has(output.status)
      ) {
        return { kind: "alloy", status: output.status, output };
      }
    }
  }
  throw new Error(`Unexpected ${request.engine} Wasm response`);
};

export const createEngine = async (engine: Engine, bytes: Uint8Array) => {
  const module = await WebAssembly.compile(new Uint8Array(bytes));
  const { exports } = await WebAssembly.instantiate(module);
  const memory = exports.memory;
  if (!(memory instanceof WebAssembly.Memory))
    throw new Error(`Missing ${engine} Wasm memory`);
  const method = (name: string) => {
    const entry = exports[`${engine}_${name}`];
    if (typeof entry !== "function")
      throw new Error(`Missing ${engine}_${name}`);
    return entry;
  };
  if (method("abi_version")() !== 1)
    throw new Error(`Unsupported ${engine} Wasm ABI`);
  const resize = method("input_resize");
  const dispatch = method("dispatch");
  const outputPtr = method("output_ptr");
  const outputLen = method("output_len");
  const encoder = new TextEncoder();
  const decoder = new TextDecoder("utf-8", { fatal: true });

  const call = (payload: unknown): unknown => {
    const input = encoder.encode(JSON.stringify(payload));
    const pointer = resize(input.byteLength) >>> 0;
    new Uint8Array(memory.buffer, pointer, input.byteLength).set(input);
    dispatch();
    const output = new Uint8Array(
      memory.buffer,
      outputPtr() >>> 0,
      outputLen() >>> 0,
    );
    return JSON.parse(decoder.decode(output));
  };

  return (request: ParseOrAlloyRequest): PlaygroundResult => {
    if (request.engine !== engine)
      throw new Error(`Expected a ${engine} request`);
    const { source } = request;
    if (request.engine === "rtla")
      return readResult(request, call({ kind: request.kind, source }));
    if (request.action === "outline")
      return readOutline(
        call({ version: 1, request: { kind: "outline", source } }),
        call({
          version: 1,
          request: { kind: "lint", source, maxWork: request.maxWork },
        }),
      );
    return readResult(
      request,
      call({
        version: 1,
        request: {
          kind: "analyze",
          source,
          command: request.command,
          maxWork: request.maxWork,
        },
      }),
    );
  };
};

export const runTlaModel = async (
  bytes: Uint8Array,
  { source, config, bounds }: TlaCheckRequest,
): Promise<PlaygroundResult> => {
  const core = await createPortableWasm(bytes);
  try {
    const program = compileTlaSource(core, { source, config });
    const result = checkSafety(core, program, bounds);
    return {
      kind: "check",
      status: result.status,
      output: result,
      variables: program.variables,
    };
  } catch (error) {
    if (!(error instanceof PortableCoreError)) throw error;
    return {
      kind: "error",
      status: "error",
      output: { code: error.code, message: error.message },
    };
  }
};
