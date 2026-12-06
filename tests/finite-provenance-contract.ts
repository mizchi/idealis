import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import type { Model } from "../packages/idealis/src/contracts.js";
import {
  checkFiniteProvenance,
  compactFiniteModel,
  compileFiniteModel,
  createFiniteProvenance,
  parseFiniteProvenance,
} from "../packages/idealis/src/finite.js";
import { IDEALIS_VERSION } from "../packages/idealis/src/version.js";

const counter = (limit: number): Model<number, string, number> => ({
  name: "counter",
  initial: () => [{ state: 0, observation: 0 }],
  actions: (state) => (state < limit ? ["inc"] : []),
  step: (state) => [{ state: state + 1, observation: state + 1 }],
  key: (state) => String(state),
});

const bounds = { maxDepth: 10, maxStates: 100 };
const sources = { "models/counter.model.ts": "export const limit = 2;\n" };

const compiled = (limit = 2, b = bounds) => {
  const compilation = compileFiniteModel(counter(limit), b);
  assert.ok(compilation.model);
  return { compilation, model: compilation.model };
};

export const registerFiniteProvenanceContract = (
  test: (name: string, run: () => void | Promise<void>) => unknown,
): void => {
  test("the embedded idealis version follows package.json", async () => {
    const pkg = JSON.parse(
      await readFile("packages/idealis/package.json", "utf8"),
    ) as { version: string };
    assert.equal(IDEALIS_VERSION, pkg.version);
  });

  test("provenance records producer, artifact digest, compilation and sources", async () => {
    const { compilation } = compiled();
    const provenance = await createFiniteProvenance(compilation, {
      bounds,
      sources,
    });
    assert.equal(provenance.format, "modelt.finite-provenance");
    assert.equal(provenance.version, 1);
    assert.deepEqual(provenance.producer, {
      name: "@mizchi/idealis",
      version: IDEALIS_VERSION,
    });
    assert.equal(provenance.artifact.name, "counter");
    assert.match(provenance.artifact.sha256, /^[0-9a-f]{64}$/);
    assert.deepEqual(provenance.compilation, {
      states: 3,
      edges: 2,
      bounds,
    });
    assert.deepEqual(Object.keys(provenance.sources), [
      "models/counter.model.ts",
    ]);
    assert.match(
      provenance.sources["models/counter.model.ts"]!,
      /^[0-9a-f]{64}$/,
    );
    assert.deepEqual(
      parseFiniteProvenance(JSON.parse(JSON.stringify(provenance))),
      provenance,
    );
  });

  test("bounded and empty compilations have no artifact to record", async () => {
    const small = { maxDepth: 1, maxStates: 100 };
    const bounded = compileFiniteModel(counter(5), small);
    assert.equal(bounded.status, "bounded");
    for (const compilation of [
      bounded,
      { status: "empty", states: 0, edges: 0 } as const,
    ])
      await assert.rejects(
        createFiniteProvenance(compilation, { bounds: small, sources }),
        /has no artifact to record/,
      );
  });

  test("expanded and compact encodings of one model share a digest", async () => {
    const { compilation, model } = compiled();
    const provenance = await createFiniteProvenance(compilation, {
      bounds,
      sources,
    });
    assert.deepEqual(
      await checkFiniteProvenance(provenance, {
        sources,
        artifact: compactFiniteModel(model),
      }),
      { status: "fresh" },
    );
  });

  test("unchanged inputs and artifact are fresh", async () => {
    const { compilation, model } = compiled();
    const provenance = await createFiniteProvenance(compilation, {
      bounds,
      sources,
    });
    assert.deepEqual(
      await checkFiniteProvenance(provenance, { sources, artifact: model }),
      { status: "fresh" },
    );
    assert.deepEqual(await checkFiniteProvenance(provenance, { sources }), {
      status: "fresh",
    });
  });

  test("every kind of drift is reported, not just the first", async () => {
    const { compilation } = compiled();
    const provenance = await createFiniteProvenance(compilation, {
      bounds,
      sources: { ...sources, "models/gone.ts": "x" },
      producer: { name: "@mizchi/idealis", version: "0.0.0-old" },
    });
    const result = await checkFiniteProvenance(provenance, {
      sources: {
        "models/counter.model.ts": "export const limit = 3;\n",
        "models/new.ts": "y",
      },
      artifact: compiled(3).model,
    });
    assert.equal(result.status, "stale");
    assert.deepEqual(result.status === "stale" ? result.reasons : [], [
      { kind: "producer", recorded: "0.0.0-old", current: IDEALIS_VERSION },
      { kind: "source-changed", name: "models/counter.model.ts" },
      { kind: "source-removed", name: "models/gone.ts" },
      { kind: "source-added", name: "models/new.ts" },
      { kind: "artifact" },
    ]);
  });

  test("malformed provenance is rejected", () => {
    for (const bad of [
      null,
      { format: "modelt.finite-model", version: 1 },
      { format: "modelt.finite-provenance", version: 2 },
    ])
      assert.throws(() => parseFiniteProvenance(bad));
  });
};
