import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import {
  copyFile,
  cp,
  mkdir,
  mkdtemp,
  readFile,
  readdir,
  rm,
  writeFile,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import type { PortableCommand } from "../../../packages/idealis/src/contracts.js";
import { digest } from "../usable/provenance.js";
import {
  inventory,
  jarSha256,
  limits,
  mergeRows,
  type ModelCase,
  moduleReferences,
  type Row,
  type Shard,
  shardCases,
  statuses,
  upstreamDirectory,
  upstreamRevision,
} from "./corpus.js";
import {
  compare,
  confirmViolationOrder,
  observeCandidate,
  observeTlc,
  type ProcessLog,
} from "./observe.js";

const toolFiles = [
  "idealis-core",
  "idealis_core.wasm",
  "tla2tools.jar",
] as const;
const wasmWorker = fileURLToPath(new URL("./wasm-worker.js", import.meta.url));
type Manifest = ReturnType<typeof inventory> & {
  readonly idealisRevision: string;
  readonly upstreamRevision: string;
  readonly shards: number;
  readonly limits: typeof limits;
  readonly tools: readonly string[];
  readonly corpusHash: string;
};

const shaFile = async (path: string) => digest(await readFile(path));
const toolHashes = (bundle: string) =>
  Promise.all(toolFiles.map((name) => shaFile(join(bundle, name))));
const save = (path: string, value: unknown) =>
  writeFile(path, JSON.stringify(value, null, 2) + "\n", { flag: "wx" });
const load = async <T>(path: string): Promise<T> =>
  JSON.parse(await readFile(path, "utf8"));
const git = (cwd: string, args: string[]) =>
  execFileSync("git", args, { cwd, encoding: "utf8" });
const idealisRevision = () =>
  process.env.GITHUB_SHA ?? git(".", ["rev-parse", "HEAD"]).trim();
const positiveInteger = (value: string) => {
  const number = Number(value);
  assert.ok(Number.isSafeInteger(number) && number > 0);
  return number;
};

async function tree(root: string) {
  const entries = await readdir(root, { recursive: true, withFileTypes: true });
  assert.ok(
    entries.every((entry) => entry.isFile() || entry.isDirectory()),
    "Unexpected entry in input tree",
  );
  const prefixLength = root.length + 1;
  const names = entries
    .filter((entry) => entry.isFile())
    .map((entry) => join(entry.parentPath, entry.name).slice(prefixLength))
    .sort();
  const hashes = await Promise.all(
    names.map(async (name) => [name, await shaFile(join(root, name))]),
  );
  return { names, hash: digest(JSON.stringify(hashes)) };
}

async function prepare(
  upstream: string,
  bundle: string,
  native: string,
  wasm: string,
  jar: string,
  shardCount: string,
) {
  assert.equal(git(upstream, ["rev-parse", "HEAD"]).trim(), upstreamRevision);
  git(upstream, [
    "diff",
    "--exit-code",
    upstreamRevision,
    "--",
    upstreamDirectory,
  ]);
  const tracked = git(upstream, [
    "ls-tree",
    "-r",
    "-z",
    "--name-only",
    upstreamRevision,
    "--",
    upstreamDirectory,
  ])
    .split("\0")
    .filter(Boolean);
  assert.ok(tracked.length);
  await mkdir(bundle);
  const destination = join(bundle, "test-model");
  for (const file of tracked) {
    // TLC automatically loads upstream test overrides when class files are present.
    // The published jar cannot load those JUnit classes (tlaplus/tlaplus#964).
    if (/\.(?:class|jar|java)$/.test(file)) continue;
    const path = join(destination, file.slice(upstreamDirectory.length + 1));
    await mkdir(dirname(path), { recursive: true });
    await copyFile(join(upstream, file), path);
  }
  for (const [index, path] of [native, wasm, jar].entries()) {
    const name = toolFiles[index];
    assert.ok(name);
    await copyFile(path, join(bundle, name));
  }
  const tools = await toolHashes(bundle);
  assert.equal(tools[2], jarSha256, "Use the pinned TLC 1.7.4 jar");
  const { names, hash } = await tree(destination);
  const manifest: Manifest = {
    idealisRevision: idealisRevision(),
    upstreamRevision,
    shards: positiveInteger(shardCount),
    tools,
    corpusHash: hash,
    limits,
    ...inventory(names),
  };
  assert.ok(manifest.cases.length && manifest.shards <= manifest.cases.length);
  await save(join(bundle, "manifest.json"), manifest);
  console.log(
    `${manifest.cases.length} configs; ${manifest.cases.filter((item) => item.module === null).length} unmapped; ${manifest.unconfigured.length} modules without configs`,
  );
}

function execute(
  command: string,
  args: string[],
  cwd: string,
  input = "",
): ProcessLog {
  const result = spawnSync(command, args, {
    cwd,
    input,
    encoding: "utf8",
    timeout: limits.timeoutMs,
    maxBuffer: limits.maxBuffer,
    killSignal: "SIGKILL",
    env: { ...process.env, LANG: "C", LC_ALL: "C" },
  });
  return {
    exit: result.status,
    signal: result.signal,
    error:
      (result.error as NodeJS.ErrnoException | undefined)?.code ??
      result.error?.message ??
      null,
    stdout: result.stdout ?? "",
    stderr: result.stderr ?? "",
  };
}

async function dependencies(directory: string, module: string, source: string) {
  const parsed = new Set([module]);
  const local: Record<string, string> = Object.create(null);
  async function visit(text: string) {
    for (const name of moduleReferences(text)) {
      if (parsed.has(name)) continue;
      parsed.add(name);
      let dependency: string;
      try {
        dependency = await readFile(join(directory, name + ".tla"), "utf8");
      } catch (error) {
        if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error;
        continue; // Both engines resolve built-ins from their own distribution.
      }
      local[name] = dependency;
      await visit(dependency);
    }
  }
  await visit(source);
  return local;
}

async function runCase(
  bundle: string,
  java: string,
  target: string,
  item: ModelCase,
): Promise<Row> {
  if (!item.module)
    return {
      config: item.config,
      status: "unmapped",
      differences: ["No upstream root module mapping"],
    };
  const scratch = await mkdtemp(join(tmpdir(), "idealis-tlc-upstream-"));
  try {
    const workspace = join(scratch, "test-model");
    await cp(join(bundle, "test-model"), workspace, { recursive: true });
    const cwd = join(workspace, dirname(item.config));
    assert.equal(dirname(item.config), dirname(item.module));
    const path = join(workspace, item.module);
    const [source, config] = await Promise.all([
      readFile(path, "utf8"),
      readFile(join(workspace, item.config), "utf8"),
    ]);
    const modules = await dependencies(
      cwd,
      basename(item.module, ".tla"),
      source,
    );
    const request: PortableCommand = {
      version: 1,
      request: {
        kind: "check-tla",
        source,
        config,
        modules,
        irVersion: limits.irVersion,
        bounds: limits.native,
      },
    };
    const input = JSON.stringify(request) + "\n";
    const args = [
      `-Xmx${limits.tlc.heapMiB}m`,
      "-XX:+UseParallelGC",
      `-Djava.io.tmpdir=${scratch}`,
      "-jar",
      join(bundle, "tla2tools.jar"),
      "-tool",
      "-cleanup",
      "-workers",
      String(limits.tlc.workers),
      "-seed",
      String(limits.tlc.seed),
      "-config",
      basename(item.config),
      basename(item.module),
    ];
    const referenceLog = execute(java, args, cwd);
    const nativeLog = execute(join(bundle, "idealis-core"), [], scratch, input);
    const wasmLog = execute(
      process.execPath,
      [wasmWorker, join(bundle, "idealis_core.wasm")],
      scratch,
      input,
    );
    const reference = observeTlc(referenceLog);
    const native = observeCandidate(nativeLog);
    const wasm = observeCandidate(wasmLog);
    let row = compare(item.config, reference, native, wasm);
    let finalCheck:
      | {
          args: string[];
          reference: ReturnType<typeof observeTlc>;
          log: ProcessLog;
        }
      | undefined;
    if (
      row.status === "difference" &&
      reference.status === "liveness-violation" &&
      "result" in native &&
      native.result.status === "deadlock"
    ) {
      const finalArgs = args.toSpliced(
        args.indexOf("-config"),
        0,
        "-lncheck",
        "final",
      );
      const log = execute(java, finalArgs, cwd);
      finalCheck = { args: finalArgs, reference: observeTlc(log), log };
      row = confirmViolationOrder(row, reference, finalCheck.reference, native);
    }
    if (
      item.config === "DieHardTLA.cfg" &&
      (reference.status !== "complete" ||
        reference.states !== 16 ||
        reference.generated !== 97)
    )
      row = {
        config: item.config,
        status: "difference",
        differences: ["TLC DieHardTLA control changed"],
      };
    if (
      item.config === "DoInitFunctor/DoInitFunctorInvariant.cfg" &&
      (reference.name !== "NotNine" ||
        !/^x = 9\r?$/m.test(referenceLog.stdout) ||
        !("result" in native) ||
        native.result.violation?.trace.length !== 1 ||
        native.result.violation?.trace[0]?.values[0]?.type !== "int" ||
        native.result.violation?.trace[0]?.values[0]?.value !== "9")
    )
      row = {
        config: item.config,
        status: "difference",
        differences: ["NotNine control did not report x = 9 in both engines"],
      };
    await save(target, {
      ...row,
      reference,
      native,
      wasm,
      module: item.module,
      modules: Object.keys(modules),
      instructions: { tlc: args, request: request.request.kind },
      logs: { tlc: referenceLog, native: nativeLog, wasm: wasmLog },
      ...(finalCheck ? { finalCheck } : {}),
    });
    return row;
  } finally {
    await rm(scratch, { recursive: true, force: true });
  }
}

async function readManifest(bundle: string) {
  const path = join(bundle, "manifest.json");
  const manifest = await load<Manifest>(path);
  assert.equal(manifest.upstreamRevision, upstreamRevision);
  assert.equal(manifest.idealisRevision, idealisRevision());
  assert.deepEqual(manifest.limits, limits);
  return { manifest, identity: await shaFile(path) };
}

async function run(
  bundlePath: string,
  java: string,
  output: string,
  command: "case" | "shard",
  selection: string,
) {
  const bundle = resolve(bundlePath);
  const { manifest, identity } = await readManifest(bundle);
  assert.deepEqual(await toolHashes(bundle), manifest.tools);
  assert.equal(manifest.tools[2], jarSha256);
  const { names, hash } = await tree(join(bundle, "test-model"));
  assert.equal(hash, manifest.corpusHash);
  assert.deepEqual(inventory(names), {
    cases: manifest.cases,
    unconfigured: manifest.unconfigured,
  });
  const index = Number(selection);
  if (command === "shard")
    assert.ok(Number.isInteger(index) && index >= 0 && index < manifest.shards);
  const cases =
    command === "shard"
      ? shardCases(manifest.cases, index, manifest.shards)
      : manifest.cases.filter((item) => item.config === selection);
  assert.ok(cases.length, "No cases selected");
  await mkdir(output);
  const javaPath = java.includes("/") ? resolve(java) : java;
  const version = execute(javaPath, ["-version"], process.cwd());
  assert.equal(version.exit, 0, version.stderr);
  assert.match(version.stderr, /version "21[."]/);
  await save(join(output, "toolchain.json"), {
    java: version.stderr,
    node: process.version,
    arch: process.arch,
  });
  const rows: Row[] = [];
  for (const [ordinal, item] of cases.entries()) {
    const row = await runCase(
      bundle,
      javaPath,
      join(output, `case-${ordinal}.json`),
      item,
    );
    rows.push(row);
    console.log(row.status, row.config, ...row.differences);
  }
  await save(join(output, "report.json"), {
    manifest: identity,
    shard: command === "shard" ? index : null,
    rows,
  });
}

async function merge(bundle: string, reportsDir: string, output: string) {
  const { manifest, identity } = await readManifest(bundle);
  const files = await readdir(reportsDir, { recursive: true });
  const reports = await Promise.all(
    files
      .filter((file) => basename(file) === "report.json")
      .map((file) => load<Shard>(join(reportsDir, file))),
  );
  const rows = mergeRows(
    manifest.cases.map(({ config }) => config),
    manifest.shards,
    identity,
    reports,
  );
  const counts = Object.fromEntries(
    statuses.map((status) => [
      status,
      rows.filter((row) => row.status === status).length,
    ]),
  );
  const controlFailures = [
    "DieHardTLA.cfg",
    "DoInitFunctor/DoInitFunctorInvariant.cfg",
  ].filter(
    (id) => rows.find(({ config }) => config === id)?.status !== "matched",
  );
  const actionable = rows.filter(({ status }) => status !== "matched");
  const markdown = [
    "# TLC upstream model audit",
    "",
    `${rows.length} configurations inventoried. ${manifest.unconfigured.length} modules have no mapped configuration.`,
    "",
    "| Status | Cases |",
    "| --- | ---: |",
    ...Object.entries(counts).map(
      ([status, count]) => `| ${status} | ${count} |`,
    ),
    "",
    ...(controlFailures.length
      ? [`Control failures: ${controlFailures.join(", ")}`, ""]
      : []),
    "## Outcomes to inspect",
    "",
    ...actionable.map(({ config, status }) => `- \`${config}\` — ${status}`),
    "",
  ].join("\n");
  await mkdir(output);
  await save(join(output, "summary.json"), {
    manifest: identity,
    counts,
    controlFailures,
    rows,
  });
  await writeFile(join(output, "summary.md"), markdown, { flag: "wx" });
  console.log(markdown);
  assert.deepEqual(controlFailures, [], "Required controls did not match");
  assert.equal(
    counts["execution-error"],
    0,
    "An idealis process failed to run or returned an invalid response",
  );
  assert.equal(counts["backend-difference"], 0, "Native and Wasm differed");
}

const [mode, ...args] = process.argv.slice(2);
if (mode === "prepare" && args.length === 6)
  await prepare(...(args as [string, string, string, string, string, string]));
else if ((mode === "case" || mode === "shard") && args.length === 4) {
  const [bundle, java, output, select] = args as [
    string,
    string,
    string,
    string,
  ];
  await run(bundle, java, output, mode, select);
} else if (mode === "merge" && args.length === 3)
  await merge(...(args as [string, string, string]));
else
  throw new Error(
    "Use prepare <upstream> <bundle> <native> <wasm> <jar> <shards>, shard|case <bundle> <java> <output> <shard|config>, or merge <bundle> <reports> <output>",
  );
