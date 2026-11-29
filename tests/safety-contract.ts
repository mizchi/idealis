import assert from "node:assert/strict";
import {
  BackendContractError,
  parseBackendRequest,
  parseBackendResult,
} from "../packages/idealis/src/backend.js";
import type { BackendRequest } from "../packages/idealis/src/contracts.js";
import { PortableCoreError } from "../packages/idealis/src/portable-value.js";
import { decodeSafetyCoverageReport } from "../packages/idealis/src/safety-coverage.js";
import { decodeSafetyResult } from "../packages/idealis/src/safety.js";
import { compileTlaSafety } from "../packages/idealis/src/tla-safety.js";

export const registerSafetyContract = (
  test: (name: string, run: () => void | Promise<void>) => unknown,
): void => {
  const source =
    "---- MODULE Counter ----\nEXTENDS Naturals\nVARIABLE x\nInit == x = 0\nNext == x' = x + 1\nSafe == x < 3\n====";
  const config = "INIT Init\nNEXT Next\nINVARIANT Safe";
  test("coverage validates counts, exact fields and conservation of totals", () => {
    const row = {
      name: "Init",
      attempts: 1,
      enabled: 1,
      generated: 1,
      distinct: 1,
      work: 4,
    };
    const report = {
      result: {
        status: "complete",
        reason: null,
        states: 1,
        generated: 2,
        depth: 0,
        work: 9,
        violation: null,
      },
      coverage: {
        initial: [row],
        next: [{ ...row, name: "Next", distinct: 0, work: 3 }],
        unattributedWork: 2,
      },
    };
    assert.deepEqual(decodeSafetyCoverageReport(report), report);
    for (const coverage of [
      { ...report.coverage, extra: 1 },
      { ...report.coverage, unattributedWork: -1 },
      { ...report.coverage, unattributedWork: 1.5 },
      { ...report.coverage, unattributedWork: 0 },
      { ...report.coverage, initial: null },
      ...[
        { ...row, extra: true },
        { ...row, name: 1 },
        { ...row, attempts: 0 },
        { ...row, enabled: 2 },
        { ...row, enabled: 0 },
        { ...row, distinct: 2 },
        { ...row, work: Number.MAX_SAFE_INTEGER + 1 },
        { ...row, work: 0 },
        { ...row, generated: 0 },
        null,
      ].map((inner) => ({ ...report.coverage, initial: [inner] })),
    ])
      assert.throws(
        () => decodeSafetyCoverageReport({ ...report, coverage }),
        PortableCoreError,
      );
    assert.throws(
      () => decodeSafetyCoverageReport({ ...report, extra: 1 }),
      PortableCoreError,
    );
    assert.throws(
      () => decodeSafetyCoverageReport({ coverage: report.coverage }),
      PortableCoreError,
    );
  });
  test("safety results accept work-proportional counts up to the safe integer and keep states and depth at u32", () => {
    const result = {
      status: "complete",
      reason: null,
      states: 1,
      generated: 2,
      depth: 0,
      work: 9,
      violation: null,
    };
    const refuses = (value: unknown, message: string) =>
      assert.throws(
        () => decodeSafetyResult(value),
        (error) =>
          error instanceof PortableCoreError &&
          error.code === "protocol" &&
          error.message === message,
      );
    for (const wide of [2 ** 32 + 10_000, Number.MAX_SAFE_INTEGER])
      for (const field of ["work", "generated"] as const) {
        const wideResult = { ...result, [field]: wide };
        assert.deepEqual(decodeSafetyResult(wideResult), wideResult);
      }
    for (const field of ["work", "generated"] as const)
      refuses(
        { ...result, [field]: Number.MAX_SAFE_INTEGER + 1 },
        "Invalid safety result count",
      );
    for (const field of ["states", "depth"] as const)
      refuses({ ...result, [field]: 2 ** 32 }, "Invalid safety result count");
  });
  test("coverage accepts work-proportional counts up to the safe integer and keeps distinct at u32", () => {
    const wide = (init: number, next: number, unattributed: number) => ({
      result: {
        status: "complete",
        reason: null,
        states: 1,
        generated: init + next,
        depth: 0,
        work: 0,
        violation: null,
      },
      coverage: {
        initial: [
          {
            name: "Init",
            attempts: init,
            enabled: init - 3,
            generated: init,
            distinct: 1,
            work: init,
          },
        ],
        next: [
          {
            name: "Next",
            attempts: next,
            enabled: next,
            generated: next,
            distinct: 0,
            work: next,
          },
        ],
        unattributedWork: unattributed,
      },
    });
    const balanced = (init: number, next: number, unattributed: number) => {
      const report = wide(init, next, unattributed);
      return {
        ...report,
        result: { ...report.result, work: init + next + unattributed },
      };
    };
    const narrow = balanced(4, 3, 2);
    for (const attempts of [2 ** 32 + 5, Number.MAX_SAFE_INTEGER]) {
      const report = {
        ...narrow,
        coverage: {
          ...narrow.coverage,
          initial: [{ ...narrow.coverage.initial[0], attempts }],
        },
      };
      assert.deepEqual(decodeSafetyCoverageReport(report), report);
    }
    for (const report of [
      balanced(2 ** 32 + 10_000, 3, 2),
      balanced(2 ** 32 + 5, 2 ** 32 + 7, 2 ** 32 + 4),
      balanced(Number.MAX_SAFE_INTEGER - 5, 3, 2),
    ])
      assert.deepEqual(decodeSafetyCoverageReport(report), report);
    const base = balanced(2 ** 32 + 10_000, 3, 2);
    const refused = (coverage: unknown) =>
      assert.throws(
        () => decodeSafetyCoverageReport({ ...base, coverage }),
        (error) =>
          error instanceof PortableCoreError &&
          error.code === "protocol" &&
          error.message === "Invalid safety coverage count",
      );
    const [row] = base.coverage.initial;
    for (const field of ["attempts", "enabled", "generated", "work"] as const)
      refused({
        ...base.coverage,
        initial: [{ ...row, [field]: Number.MAX_SAFE_INTEGER + 1 }],
      });
    refused({
      ...base.coverage,
      unattributedWork: Number.MAX_SAFE_INTEGER + 1,
    });
    refused({ ...base.coverage, initial: [{ ...row, distinct: 2 ** 32 }] });
  });
  test("backend explicit bounds and progress accept wide work counts and keep states and depth at u32", () => {
    const scope = {
      modelId: "ring:v1",
      propertyId: "Safe:v1",
      semantics: "tlc-1.7.4-int32",
      assumptions: [],
    };
    const request = (bounds: Record<string, number>): BackendRequest<null> => ({
      format: "modelt.backend-request",
      version: 1,
      scope,
      query: {
        kind: "explicit",
        bounds: { maxDepth: 10, maxStates: 100, maxWork: 1000, ...bounds },
      },
      input: null,
    });
    const result = (progress: Record<string, number>) => ({
      format: "modelt.backend-result",
      version: 1,
      backend: { id: "checker", version: "1" },
      scope,
      query: request({}).query,
      initialization: "nonempty",
      outcome: { kind: "explicit-complete", states: 1 },
      progress: { states: 1, generated: 2, depth: 0, work: 9, ...progress },
    });
    for (const maxWork of [2 ** 32 + 10_000, Number.MAX_SAFE_INTEGER]) {
      const { query } = parseBackendRequest(request({ maxWork }));
      assert.equal(query.kind === "explicit" && query.bounds.maxWork, maxWork);
    }
    assert.throws(
      () =>
        parseBackendRequest(request({ maxWork: Number.MAX_SAFE_INTEGER + 1 })),
      BackendContractError,
    );
    for (const bound of ["maxStates", "maxDepth"])
      assert.throws(
        () => parseBackendRequest(request({ [bound]: 2 ** 32 })),
        BackendContractError,
      );
    for (const wide of [2 ** 32 + 10_000, Number.MAX_SAFE_INTEGER]) {
      assert.equal(
        parseBackendResult(result({ generated: wide })).progress?.generated,
        wide,
      );
      assert.equal(
        parseBackendResult(result({ work: wide })).progress?.work,
        wide,
      );
    }
    for (const field of ["generated", "work"])
      assert.throws(
        () =>
          parseBackendResult(result({ [field]: Number.MAX_SAFE_INTEGER + 1 })),
        (error) =>
          error instanceof BackendContractError &&
          error.message === "Invalid backend count",
      );
    for (const field of ["states", "depth"])
      assert.throws(
        () => parseBackendResult(result({ [field]: 2 ** 32 })),
        (error) =>
          error instanceof BackendContractError &&
          error.message === "Invalid backend count",
      );
  });
  test("safety compilation produces a portable program without enumerating reachable states", () => {
    const program = compileTlaSafety({ source, config });
    assert.deepEqual(program.variables, ["x"]);
    assert.equal(program.format, "modelt.safety-program");
    assert.equal(program.next.length, 1);
    assert.ok(JSON.stringify(program).length < 1000);
    assert.equal(program.invariants[0]?.name, "Safe");
  });
  test("safety compilation rejects unsupported configuration instead of ignoring it", () => {
    for (const suffix of [
      "CONSTRAINT Safe",
      "ACTION_CONSTRAINT Next",
      "VIEW x",
      "SYMMETRY Safe",
      "POSTCONDITION Safe",
    ])
      assert.throws(() =>
        compileTlaSafety({ source, config: `${config}\n${suffix}` }),
      );
    assert.throws(() =>
      compileTlaSafety({ source, config: "SPECIFICATION Spec" }),
    );
    assert.equal(
      compileTlaSafety({ source, config: `${config}\nPROPERTY Safe` })
        .initialProperties?.[0]?.name,
      "Safe",
    );
    assert.equal(
      compileTlaSafety({
        source: source.replace("Naturals", "Sequences"),
        config,
      }).next.length,
      1,
    );
    assert.equal(
      compileTlaSafety({
        source: source.replace("x' = x + 1", "x' = <<x>>"),
        config,
      }).next[0]?.steps[0]?.kind,
      "assign",
    );
  });
  test("safety compilation rejects missing arithmetic imports and constant NEXT", () => {
    assert.throws(() =>
      compileTlaSafety({
        source: source.replace("EXTENDS Naturals\n", ""),
        config,
      }),
    );
    assert.throws(() =>
      compileTlaSafety({
        source: source.replace("x' = x + 1", "FALSE"),
        config,
      }),
    );
  });
  test("safety compilation rejects unbound, recursive and conflicting symbols", () => {
    assert.throws(() =>
      compileTlaSafety({
        source: source.replace("x + 1", "missing + 1"),
        config,
      }),
    );
    assert.throws(() =>
      compileTlaSafety({ source: source.replace("x + 1", "Next"), config }),
    );
    assert.throws(() =>
      compileTlaSafety({
        source: source.replace("VARIABLE x", "VARIABLE x\nF(x) == x"),
        config,
      }),
    );
    assert.throws(() =>
      compileTlaSafety({
        source: source.replace("Safe == x < 3", "Safe == x' < 3"),
        config,
      }),
    );
  });
  test("safety result validates lasso boundaries and preserves compound snapshots", () => {
    const result = {
      status: "liveness-violation",
      reason: null,
      states: 1,
      generated: 2,
      depth: 0,
      work: 10,
      violation: {
        name: "P",
        trace: [
          {
            action: null,
            values: [{ type: "list", value: [{ type: "int", value: "1" }] }],
          },
        ],
        loopStart: 0,
        loopAction: "<stuttering>",
      },
    };
    assert.deepEqual(decodeSafetyResult(result), result);
    for (const violation of [
      { ...result.violation, loopStart: 1 },
      { ...result.violation, loopStart: -1 },
      { ...result.violation, loopStart: "0" },
      { ...result.violation, loopAction: null },
      { name: "P", trace: result.violation.trace },
    ])
      assert.throws(() => decodeSafetyResult({ ...result, violation }));
    assert.throws(() =>
      decodeSafetyResult({ ...result, status: "invariant-violation" }),
    );
  });
};
