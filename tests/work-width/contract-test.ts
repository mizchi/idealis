import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { after, test } from "node:test";
import { startNative } from "../../evals/experiments/usable/native.js";
import type {
  PortableCommand,
  PortableOutput,
  SafetyProgram,
} from "../../packages/idealis/src/contracts.js";
import { PortableCoreError } from "../../packages/idealis/src/portable-value.js";
import { createPortableWasm } from "../../packages/idealis/src/portable-wasm.js";
import { prepareSafetyProgram } from "../../packages/idealis/src/prepared-safety.js";
import { decodeSafetyCoverageReport } from "../../packages/idealis/src/safety-coverage.js";
import { decodeSafetyResult } from "../../packages/idealis/src/safety.js";
import { compileTlaSafety } from "../../packages/idealis/src/tla-safety.js";
import { nativePath, wasmPath } from "../ci/tlc-build.js";

const directory = "fixtures/work-width";
const source = await readFile(`${directory}/WorkBudget.tla`, "utf8");
const config = await readFile(`${directory}/WorkBudget_10_50.cfg`, "utf8");
const refusal = "Invalid safety bounds: maxWork exceeds 9007199254740991";
const widths = [
  1_000_000,
  4_294_967_295,
  2 ** 32 + 10_000,
  Number.MAX_SAFE_INTEGER,
] as const;
const baseline = widths[0];
const refused = Number.MAX_SAFE_INTEGER + 1;

const bounds = (maxWork: number) => ({
  maxDepth: 100_000,
  maxStates: 4_294_967_295,
  maxWork,
});

interface Prepared {
  readonly check: (maxWork: number) => Promise<unknown>;
  readonly release: () => Promise<void>;
}
interface Host {
  readonly name: string;
  readonly request: (command: PortableCommand) => Promise<PortableOutput>;
  readonly prepare: (program: SafetyProgram) => Promise<Prepared>;
}

const core = await createPortableWasm(await readFile(wasmPath));
const native = startNative(nativePath);
after(() => native.close());

const wasmHost: Host = {
  name: "Wasm",
  request: async (command) => core.request(command),
  prepare: async (program) => {
    const prepared = prepareSafetyProgram(core, program);
    return {
      check: async (maxWork) => prepared.check(bounds(maxWork)),
      release: async () => prepared.release(),
    };
  },
};
const nativeRequest = async (
  command: PortableCommand,
): Promise<PortableOutput> => {
  const reply = (await native.request(command)) as
    | PortableOutput
    | {
        kind: "error";
        code: string;
        message: string;
      };
  if (reply.kind === "error")
    throw new PortableCoreError(
      reply.code === "value" ? "value" : "protocol",
      reply.message,
    );
  return reply;
};
const nativeHost: Host = {
  name: "native",
  request: nativeRequest,
  prepare: async (program) => {
    const prepared = await nativeRequest({
      version: 1,
      request: { kind: "prepare-safety", program },
    });
    assert.equal(prepared.kind, "safety-prepared");
    const handle = prepared.kind === "safety-prepared" ? prepared.handle : -1;
    return {
      check: async (maxWork) =>
        nativeRequest({
          version: 1,
          request: {
            kind: "check-prepared-safety",
            handle,
            bounds: bounds(maxWork),
          },
        }),
      release: async () => {
        await nativeRequest({
          version: 1,
          request: { kind: "release-safety", handle },
        });
      },
    };
  },
};
const hosts: readonly Host[] = [wasmHost, nativeHost];

const typescriptProgram = (): SafetyProgram =>
  compileTlaSafety({ source, config, irVersion: 2 });

type Cell = (host: Host, maxWork: number) => Promise<unknown>;
const cells: readonly (readonly [string, Cell])[] = [
  [
    "Rust frontend check-tla",
    (host, maxWork) =>
      host.request({
        version: 1,
        request: {
          kind: "check-tla",
          source,
          config,
          irVersion: 2,
          bounds: bounds(maxWork),
        },
      }),
  ],
  [
    "TS frontend check-safety",
    (host, maxWork) =>
      host.request({
        version: 1,
        request: {
          kind: "check-safety",
          program: typescriptProgram(),
          bounds: bounds(maxWork),
        },
      }),
  ],
  [
    "prepared check",
    async (host, maxWork) => {
      const prepared = await host.prepare(typescriptProgram());
      try {
        return await prepared.check(maxWork);
      } finally {
        await prepared.release();
      }
    },
  ],
  [
    "coverage",
    async (host, maxWork) => {
      const output = await host.request({
        version: 1,
        request: {
          kind: "check-safety-coverage",
          program: typescriptProgram(),
          bounds: bounds(maxWork),
        },
      });
      assert.equal(output.kind, "safety-coverage");
      return output.kind === "safety-coverage"
        ? decodeSafetyCoverageReport(output.report)
        : output;
    },
  ],
];

const isRefusal = (error: unknown) =>
  error instanceof PortableCoreError &&
  error.code === "protocol" &&
  error.message === refusal;

for (const host of hosts) {
  for (const [name, cell] of cells) {
    test(`work width ${host.name} ${name} keeps its response across maxWork values`, async () => {
      const expected = await cell(host, baseline);
      for (const maxWork of widths.slice(1))
        assert.deepEqual(await cell(host, maxWork), expected, `${maxWork}`);
    });
    test(`work width ${host.name} ${name} refuses maxWork 2^53 with a typed protocol error`, async () => {
      await assert.rejects(cell(host, refused), isRefusal);
    });
  }
  test(`work width ${host.name} answers the TLC counts and keeps working after a refusal`, async () => {
    const complete = async () => {
      const output = await host.request({
        version: 1,
        request: {
          kind: "check-tla",
          source,
          config,
          irVersion: 2,
          bounds: bounds(baseline),
        },
      });
      assert.equal(output.kind, "safety");
      return output.kind === "safety"
        ? decodeSafetyResult(output.result)
        : null;
    };
    const first = await complete();
    assert.deepEqual(
      first && [
        first.status,
        first.states,
        first.generated,
        first.depth,
        first.work,
      ],
      ["complete", 1331, 3631, 30, 86449],
    );
    for (const [, cell] of cells)
      await assert.rejects(cell(host, refused), isRefusal);
    assert.deepEqual(await complete(), first);
  });
  test(`work width ${host.name} refuses a JSON-unsafe maxWork as a protocol error at decode`, async () => {
    await assert.rejects(
      host.request({
        version: 1,
        request: {
          kind: "check-tla",
          source,
          config,
          irVersion: 2,
          bounds: bounds(1e21),
        },
      }),
      (error: unknown) =>
        error instanceof PortableCoreError &&
        error.code === "protocol" &&
        error.message !== refusal,
    );
  });
}
