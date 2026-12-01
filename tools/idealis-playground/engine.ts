import type {
  SafetyBounds,
  SafetyResult,
} from "../../packages/idealis/src/contracts.js";
import { PortableCoreError } from "../../packages/idealis/src/portable-value.js";
import { createPortableWasm } from "../../packages/idealis/src/portable-wasm.js";
import { checkSafety } from "../../packages/idealis/src/safety.js";
import { compileTlaSource } from "../../packages/idealis/src/tla-source.js";
import { isRecord } from "../../packages/idealis/src/trace.js";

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

const readResult = (
  request: ParseOrAlloyRequest,
  response: unknown,
): PlaygroundResult => {
  if (isRecord(response)) {
    if (
      response.kind === "error" &&
      isRecord(response.error) &&
      typeof response.error.kind === "string" &&
      typeof response.error.message === "string"
    ) {
      return {
        kind: "error",
        status: response.error.kind,
        output: response.error,
      };
    }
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

  return (request: ParseOrAlloyRequest): PlaygroundResult => {
    if (request.engine !== engine)
      throw new Error(`Expected a ${engine} request`);
    const { source } = request;
    const payload =
      request.engine === "rtla"
        ? { kind: request.kind, source }
        : {
            version: 1,
            request: {
              kind: "analyze",
              source,
              command: request.command,
              maxWork: request.maxWork,
            },
          };
    const input = encoder.encode(JSON.stringify(payload));
    const pointer = resize(input.byteLength) >>> 0;
    new Uint8Array(memory.buffer, pointer, input.byteLength).set(input);
    dispatch();
    const output = new Uint8Array(
      memory.buffer,
      outputPtr() >>> 0,
      outputLen() >>> 0,
    );
    const response: unknown = JSON.parse(decoder.decode(output));
    return readResult(request, response);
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
