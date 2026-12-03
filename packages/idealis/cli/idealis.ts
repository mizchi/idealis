#!/usr/bin/env node
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { checkModel } from "../src/checker.js";
import type { ModelMeta } from "../src/contracts.js";
import { createFiniteModel, parseFiniteModel } from "../src/finite.js";
import { defineModelMeta, extractModelMeta } from "../src/model-meta.js";
import {
  checkFiniteHistories,
  createPortableWasm,
  decodePortableTrace,
} from "../src/portable.js";

const usage =
  "Usage: idealis check <model.json> <history.json> | idealis model <model.json> | idealis meta [--import] <file>... | idealis tlc [options] spec | idealis tla [-s] [-l] spec...";

const isModel = (value: unknown): value is { name: string } =>
  typeof value === "object" &&
  value !== null &&
  typeof (value as { name?: unknown }).name === "string" &&
  ["initial", "actions", "step", "key"].every(
    (field) => typeof (value as Record<string, unknown>)[field] === "function",
  );

/**
 * Model metadata without compiling the state space. Artifacts (.json) give
 * their name; sources are read statically (`export const meta = {...}`),
 * or, with --import, executed to read `meta` or the single exported model.
 */
const readMeta = async (
  file: string,
  execute: boolean,
): Promise<{ via: string; meta: ModelMeta }> => {
  if (file.endsWith(".json")) {
    const artifact = JSON.parse(await readFile(file, "utf8")) as unknown;
    const { format, name } = (artifact ?? {}) as Record<string, unknown>;
    if (format !== "modelt.finite-model" || typeof name !== "string")
      throw new Error(`${file}: not a finite model artifact`);
    return { via: "artifact", meta: { name } };
  }
  if (!execute) {
    const meta = extractModelMeta(await readFile(file, "utf8"));
    if (!meta)
      throw new Error(
        `${file}: no static model metadata (export const meta = {...}); use --import to execute the module`,
      );
    return { via: "static", meta };
  }
  const module = (await import(pathToFileURL(resolve(file)).href)) as Record<
    string,
    unknown
  >;
  if (module.meta !== undefined)
    return { via: "import", meta: defineModelMeta(module.meta as ModelMeta) };
  const models = Object.values(module).filter(isModel);
  const [model] = models;
  if (!model || models.length > 1)
    throw new Error(`${file}: expected one exported model or a meta export`);
  return { via: "import", meta: { name: model.name } };
};

const meta = async (args: readonly string[]): Promise<void> => {
  const execute = args.includes("--import");
  const files = args.filter((arg) => arg !== "--import");
  if (files.length === 0) throw new Error(usage);
  const entries = [];
  try {
    for (const file of files)
      entries.push({ file, ...(await readMeta(file, execute)) });
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    process.exitCode = 1;
    return;
  }
  console.log(JSON.stringify(entries, null, 2));
};

const finite = async (command: string | undefined): Promise<void> => {
  const modelPath = process.argv[3];
  if (!modelPath || (command !== "check" && command !== "model"))
    throw new Error(usage);
  const model = parseFiniteModel(JSON.parse(await readFile(modelPath, "utf8")));
  if (command === "model") {
    const result = checkModel(createFiniteModel(model), {
      maxDepth: model.states.length,
      maxStates: Math.max(1, model.states.length),
    });
    console.log(
      JSON.stringify({
        status: result.status,
        states: result.states,
        edges: result.edges,
        violation: result.violation,
      }),
    );
    process.exitCode =
      result.status === "complete" ? 0 : result.status === "violation" ? 1 : 2;
  } else {
    const historyPath = process.argv[4];
    if (!historyPath) throw new Error("A history file is required");
    const trace = decodePortableTrace(await readFile(historyPath, "utf8"));
    const core = await createPortableWasm(
      await readFile(new URL(import.meta.resolve("@mizchi/idealis/core.wasm"))),
    );
    const result = checkFiniteHistories(core, model, [trace])[0];
    if (!result) throw new Error("Missing check result");
    console.log(JSON.stringify(result));
    process.exitCode =
      result.status === "matched" ? 0 : result.status === "mismatch" ? 1 : 2;
  }
};

const command = process.argv[2];
await (command === "meta" ? meta(process.argv.slice(3)) : finite(command));
