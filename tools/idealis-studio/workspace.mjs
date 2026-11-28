import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import {
  mkdir,
  mkdtemp,
  readFile,
  realpath,
  rm,
  stat,
  writeFile,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { isDeepStrictEqual, promisify } from "node:util";
import { designOverview, vocabulary } from "./design.mjs";
import { layoutGraph } from "./layout.mjs";
import { stateNames } from "./topology.js";

const exec = promisify(execFile);
const limit = 1024 * 1024;
const diagnostic = (area, error) => ({
  area,
  message: error.stderr?.trim() || error.message,
});
const list = (value) => (Array.isArray(value) ? value : []);

function inside(root, path) {
  const name = relative(root, resolve(root, path));
  if (
    !name ||
    name === ".." ||
    name.startsWith(".." + sep) ||
    isAbsolute(name)
  ) {
    throw new Error("ワークスペース外のパスです");
  }
  return name;
}

async function source(root, name) {
  const path = await realpath(join(root, name));
  inside(root, path);
  const info = await stat(path);
  if (!info.isFile() || info.size > limit)
    throw new Error(`読み込めないファイルです: ${name}`);
  return readFile(path, "utf8");
}

async function temporary(fn) {
  const path = await mkdtemp(join(tmpdir(), "idealis-studio-"));
  try {
    return await fn(path);
  } finally {
    await rm(path, { recursive: true, force: true });
  }
}

async function materialize(path, files) {
  for (const [name, text] of Object.entries(files)) {
    if (text === null) continue;
    const file = join(path, name);
    await mkdir(dirname(file), { recursive: true });
    await writeFile(file, text);
  }
}

const invoke = (checker, args, cwd) =>
  exec(checker, args, { cwd, timeout: 30_000, maxBuffer: 8 * limit });

async function collect(root, model, spec, known, compileSpec, specImports) {
  const files = Object.create(null);
  const diagnostics = [];
  const read = async (name, area) => {
    if (Object.hasOwn(files, name)) return files[name];
    try {
      files[name] = await source(root, name);
    } catch (error) {
      files[name] = null;
      diagnostics.push(diagnostic(area, error));
    }
    return files[name];
  };
  const components = [];
  let projectSpec;
  const entry = await read(model, "model");
  if (model.endsWith(".project.json") && entry !== null) {
    try {
      const { fragments, dictionary, specification } = JSON.parse(entry);
      if (!Array.isArray(fragments)) throw new Error("fragments が必要です");
      const directory = dirname(model);
      const memberPath = (parent, path) => {
        if (typeof path !== "string" || !path || isAbsolute(path)) {
          throw new Error("構成ファイルには相対パスが必要です");
        }
        const project = resolve(root, directory);
        return inside(root, join(project, inside(project, join(parent, path))));
      };
      if (dictionary) await read(memberPath(".", dictionary), "model");
      if (specification) {
        projectSpec = memberPath(".", specification);
        spec ??= projectSpec;
      }
      for (const fragment of fragments) {
        if (typeof fragment === "string" || !("component" in fragment)) {
          const path = typeof fragment === "string" ? fragment : fragment.path;
          const file = memberPath(".", path);
          await read(file, "model");
          components.push({
            file,
            name: fragment.namespace ?? path,
            ports: Object.entries(fragment.ports ?? {}).map(([name, port]) => ({
              name,
              ...port,
            })),
          });
          continue;
        }

        const descriptor = memberPath(".", fragment.component);
        const descriptorText = await read(descriptor, "model");
        if (descriptorText === null) continue;
        const {
          body,
          interface: interfaceFile,
          types = [],
          ports = {},
        } = JSON.parse(descriptorText);
        const parent = dirname(relative(directory, descriptor));
        const file = memberPath(parent, body);
        const dependencies = [
          descriptor,
          ...[interfaceFile, ...types].map((path) => memberPath(parent, path)),
        ];
        for (const dependency of [file, ...dependencies])
          await read(dependency, "model");
        components.push({
          file,
          name: fragment.namespace,
          dependencies,
          ports: Object.entries(fragment.ports ?? {}).map(([name, state]) => ({
            name,
            state,
            access: ports[name],
          })),
        });
      }
    } catch (error) {
      diagnostics.push(diagnostic("model", error));
    }
  }
  if (!spec) {
    for (const file of ["spec.ideal", "spec.json"]) {
      const candidate = join(dirname(model), file);
      const value = await source(root, candidate).catch(() => null);
      if (value === null) continue;
      files[candidate] = value;
      spec = candidate;
      break;
    }
  }
  const specSources = Object.create(null);
  const readSpecTree = async (name, depth = 0) => {
    if (Object.hasOwn(specSources, name)) return;
    if (depth >= 64 || Object.keys(specSources).length >= 256)
      throw new Error("仕様ファイルの import 上限を超えました");
    const value = await read(name, "spec");
    if (value === null) return;
    specSources[name] = value;
    if (!name.endsWith(".ideal")) return;
    for (const dependency of await specImports(name, value)) {
      if (isAbsolute(dependency) || !dependency.endsWith(".ideal"))
        throw new Error(`相対パスの .ideal が必要です: ${dependency}`);
      await readSpecTree(
        inside(root, join(dirname(name), dependency)),
        depth + 1,
      );
    }
  };

  let compiled;
  let specWarnings = [];
  try {
    if (projectSpec) await readSpecTree(projectSpec);
    if (spec) {
      await readSpecTree(spec);
      if (Object.hasOwn(specSources, spec)) {
        ({ compiled, warnings: specWarnings } = await compileSpec(
          spec,
          specSources,
        ));
      }
    }
  } catch (error) {
    diagnostics.push(diagnostic("spec", error));
  }
  if (compiled?.spec) {
    const normalize = async (ref) => {
      if (typeof ref?.path !== "string") return ref;
      try {
        const path = inside(root, ref.path);
        await read(path, "design");
        return { ...ref, path };
      } catch (error) {
        diagnostics.push(diagnostic("spec", error));
        return ref;
      }
    };
    const groundings = [];
    for (const grounding of list(compiled.spec.groundings)) {
      groundings.push(
        grounding?.model === model
          ? {
              ...grounding,
              implementation: await normalize(grounding.implementation),
              test: await normalize(grounding.test),
            }
          : grounding,
      );
    }
    compiled = { ...compiled, spec: { ...compiled.spec, groundings } };
  }
  for (const file of known) {
    // Removed fragments can still be present on disk and useful in the source view.
    if (!Object.hasOwn(files, file))
      files[file] = await source(root, file).catch(() => null);
  }
  return { files, components, diagnostics, spec, compiled, specWarnings };
}

function modelSymbols(ir, components, checks) {
  return [
    ...list(ir.relations).map((item) => ({
      kind: "state",
      name: item.name,
      value: item,
    })),
    ...list(ir.actions).map((item) => ({
      kind: "action",
      name: item.name,
      value: item,
    })),
    ...checks.map(({ rules: _rules, ...item }) => ({
      kind: "check",
      name: item.name,
      value: item,
    })),
    ...["sigs", "enums", "records", "sums"].flatMap((field) =>
      list(ir[field]).map((item) => ({
        kind: "type",
        name: item.name,
        value: item,
      })),
    ),
    ...components.map((item) => ({
      kind: "component",
      name: item.name,
      value: item,
    })),
    ...["facts", "init", "scope"].map((field) => ({
      kind: "model",
      name: field,
      value: ir[field],
    })),
  ];
}

function readSpec(document, model, checks) {
  const { spec } = document;
  if (!spec || !Array.isArray(spec.rules ?? []))
    throw new Error("仕様の spec.rules を読み込めません");
  const checkNames = new Set(checks.map(({ name }) => name));
  const rules = list(spec.rules).map((item) => {
    if (
      typeof item.id !== "string" ||
      !item.text ||
      typeof item.text !== "object" ||
      Array.isArray(item.text) ||
      !Object.values(item.text).some(
        (value) => typeof value === "string" && value.trim(),
      )
    )
      throw new Error("ルールに id と text が必要です");
    const claims = [
      ...list(item.claims),
      ...list(item.clauses)
        .filter((clause) => clause.claim)
        .map((clause) => ({ ...clause.claim, clause: clause.id })),
    ].map((claim) => ({
      ...claim,
      resolved:
        typeof claim.model === "string" &&
        claim.model === model &&
        checkNames.has(claim.check),
    }));
    return { ...item, claims };
  });
  const groundings = list(spec.groundings);
  for (const ref of groundings) {
    if (!ref || typeof ref.model !== "string")
      throw new Error("実装接続に model が必要です");
  }
  return { rules, terms: list(spec.terms), groundings };
}

async function analyze(snapshot, model, checker) {
  const diagnostics = [...snapshot.diagnostics];
  let ir = null;
  let descriptions = {};
  let domains = [];
  let contextMemberships = {};
  let modelWarnings = [];
  let dictionary = null;
  let owners = {};
  let stateDeclarations = [];
  let localization = { required: [], fallback: ["en", "ja"] };
  if (!diagnostics.some(({ area }) => area === "model")) {
    try {
      ({
        ir,
        descriptions,
        domains = [],
        contextMemberships = {},
        warnings: modelWarnings = [],
        dictionary = null,
        owners = {},
        stateDeclarations = [],
        localization,
      } = await temporary(async (path) => {
        await materialize(path, snapshot.files);
        const { stdout } = await invoke(
          checker,
          ["generate", model, "source-view"],
          path,
        );
        return JSON.parse(stdout);
      }));
    } catch (error) {
      diagnostics.push(diagnostic("model", error));
    }
  }
  const checks = [
    ...list(ir?.checks),
    ...list(ir?.transitions).map((item) => ({ ...item, kind: "transition" })),
  ].map((item) => ({ ...item, rules: [] }));
  let specification = { rules: [], terms: [], groundings: [] };
  if (snapshot.compiled) {
    try {
      specification = readSpec(snapshot.compiled, model, checks);
    } catch (error) {
      diagnostics.push(diagnostic("spec", error));
    }
  }
  specification.terms = vocabulary(specification.terms, dictionary, model);
  for (const rule of specification.rules) {
    for (const { check, resolved } of rule.claims) {
      if (!resolved) continue;
      const linked = checks.find(({ name }) => name === check);
      if (!linked.rules.includes(rule.id)) linked.rules.push(rule.id);
    }
  }
  const bySource = new Map(
    Object.entries(descriptions).map(([file, text]) => [
      relative(".", resolve(file)),
      text,
    ]),
  );
  const components = snapshot.components.map((component) => ({
    ...component,
    description: bySource.get(component.file),
  }));
  const description = bySource.get(model) ?? bySource.get(components[0]?.file);
  const stateCatalog = stateDeclarations.map((state) => ({
    ...state,
    kind: state.owner
      ? "internal"
      : new Set(state.ports.map(({ model }) => model)).size > 1
        ? "shared"
        : "project",
  }));
  const actions = list(ir?.actions);
  const design = designOverview({
    domains,
    owners,
    specification,
    stateCatalog,
    actions,
    files: snapshot.files,
    model,
  });
  diagnostics.push(
    ...design.issues.map((message) => ({ area: "design", message })),
  );
  const localizedFields = [
    ...Object.values(descriptions),
    ...domains.flatMap(({ name, contexts }) => [
      name,
      ...list(contexts).map((item) => item.name),
    ]),
    ...specification.terms.flatMap(({ name, definition }) => [
      name,
      definition,
    ]),
    ...specification.rules.flatMap(({ text, clauses }) => [
      text,
      ...list(clauses).map((clause) => clause.text),
    ]),
  ];
  const languages = [
    ...new Set([
      ...localization.fallback,
      ...localization.required,
      ...localizedFields
        .flatMap((value) => Object.keys(value ?? {}))
        .filter((tag) => tag !== "default"),
    ]),
  ];
  let graph = null;
  try {
    graph = await layoutGraph(
      components,
      Object.fromEntries(
        languages.map((tag) => [
          tag,
          stateNames(specification.terms, model, tag, localization.fallback),
        ]),
      ),
      domains.map((domain) => ({
        ...domain,
        models:
          domain.models ?? domain.contexts.flatMap(({ models }) => models),
      })),
    );
  } catch (error) {
    diagnostics.push(diagnostic("layout", error));
  }
  const symbols =
    ir && !diagnostics.some(({ area }) => area === "spec")
      ? [
          ...modelSymbols(ir, components, checks),
          ...domains.map((domain) => ({
            kind: "domain",
            name: domain.id,
            value: domain,
          })),
          ...specification.rules.map((rule) => ({
            kind: "rule",
            name: rule.id,
            value: {
              ...rule,
              claims: rule.claims.map(
                ({ resolved: _resolved, ...claim }) => claim,
              ),
            },
          })),
          ...specification.groundings
            .filter(({ id }) => id)
            .map((grounding) => ({
              kind: "grounding",
              name: grounding.id,
              value: grounding,
            })),
          ...specification.terms.map((term) => ({
            kind: "term",
            name: term.id,
            value: term,
          })),
        ]
      : null;
  return {
    symbols,
    name: ir?.name ?? model,
    files: snapshot.files,
    description,
    localization: { ...localization, languages },
    graph,
    design,
    contextMemberships,
    ruleSources: snapshot.compiled?.ruleSources ?? {},
    owners,
    stateCatalog,
    components,
    actions,
    states: list(ir?.relations),
    checks,
    ...specification,
    diagnostics,
    warnings: [...new Set([...snapshot.specWarnings, ...modelWarnings])],
  };
}

async function fileDiffs(base, current) {
  const changes = Object.keys({ ...base, ...current })
    .filter((name) => (base[name] ?? null) !== (current[name] ?? null))
    .sort();
  if (changes.length === 0) return [];
  return temporary(async (path) => {
    const output = [];
    for (const name of changes) {
      const before = base[name] ?? null;
      const after = current[name] ?? null;
      const left = before === null ? "/dev/null" : "before";
      const right = after === null ? "/dev/null" : "after";
      if (before !== null) await writeFile(join(path, left), before);
      if (after !== null) await writeFile(join(path, right), after);
      let patch;
      try {
        ({ stdout: patch } = await exec(
          "git",
          [
            "--no-pager",
            "diff",
            "--no-index",
            "--no-ext-diff",
            "--no-textconv",
            "--text",
            "--",
            left,
            right,
          ],
          { cwd: path, maxBuffer: 4 * limit },
        ));
      } catch (error) {
        if (error.code !== 1) throw error;
        patch = error.stdout;
      }
      output.push({
        name,
        status:
          before === null ? "added" : after === null ? "removed" : "modified",
        patch: patch
          .split("\n")
          .filter(
            (line, index) => index >= 4 || /^(--- |\+\+\+ |@@)/.test(line),
          )
          .join("\n"),
      });
    }
    return output;
  });
}

function symbolDiffs(base, current) {
  if (!base || !current) return null;
  const identify = ({ kind, name }) => `${kind}:${name}`;
  const original = new Map(base.map((item) => [identify(item), item]));
  const updated = new Map(current.map((item) => [identify(item), item]));
  return [...new Set([...original.keys(), ...updated.keys()])].flatMap((id) => {
    const before = original.get(id);
    const after = updated.get(id);
    if (isDeepStrictEqual(before, after)) return [];
    const { name, kind } = after ?? before;
    return [
      {
        kind,
        name,
        status: !before ? "added" : !after ? "removed" : "modified",
      },
    ];
  });
}

export async function createWorkspace({ root, model, spec, checker }) {
  root = await realpath(root);
  model = inside(root, model);
  spec = spec ? inside(root, spec) : undefined;
  checker = resolve(checker);
  let cachedSpec;
  const importsCache = new Map();
  const specImports = (file, text) => {
    const cached = importsCache.get(file);
    if (cached?.text === text) return cached.result;
    const result = temporary(async (path) => {
      await materialize(path, { [file]: text });
      const { stdout } = await invoke(checker, ["spec-imports", file], path);
      return JSON.parse(stdout);
    }).catch((error) => {
      if (importsCache.get(file)?.result === result) importsCache.delete(file);
      throw error;
    });
    importsCache.set(file, { text, result });
    return result;
  };
  const compileSpec = (file, files) => {
    if (!file.endsWith(".ideal"))
      return { compiled: JSON.parse(files[file]), warnings: [] };
    const key = JSON.stringify(files);
    if (cachedSpec?.file === file && cachedSpec.key === key)
      return cachedSpec.result;
    const result = temporary(async (path) => {
      await materialize(path, files);
      const { stdout, stderr } = await invoke(
        checker,
        ["spec-compile", file],
        path,
      );
      return {
        compiled: JSON.parse(stdout),
        warnings: stderr.trim().split("\n").filter(Boolean),
      };
    }).catch((error) => {
      if (cachedSpec?.result === result) cachedSpec = undefined;
      throw error;
    });
    cachedSpec = { file, key, result };
    return result;
  };
  const initial = await collect(
    root,
    model,
    spec,
    [],
    compileSpec,
    specImports,
  );
  const base = await analyze(initial, model, checker);
  let latest;
  let pending = Promise.resolve();
  const known = new Set(Object.keys(initial.files));
  const refresh = () => {
    const response = pending.then(async () => {
      const snapshot = await collect(
        root,
        model,
        spec,
        known,
        compileSpec,
        specImports,
      );
      for (const file of Object.keys(snapshot.files)) known.add(file);
      const revision = createHash("sha256")
        .update(JSON.stringify(snapshot))
        .digest("hex");
      if (latest?.revision === revision) return latest;
      const current = isDeepStrictEqual(initial, snapshot)
        ? base
        : await analyze(snapshot, model, checker);
      latest = {
        model,
        spec: snapshot.spec,
        revision,
        current,
        preview: {
          files: await fileDiffs(base.files, current.files),
          symbols: symbolDiffs(base.symbols, current.symbols),
        },
      };
      return latest;
    });
    pending = response.catch(() => {});
    return response;
  };
  return {
    refresh,
    async witness(check, revision) {
      const { current, revision: actual } = await refresh();
      if (revision !== actual)
        throw new Error(
          "ファイルが変更されました。表示を更新してから実行してください。",
        );
      if (!current.checks.some(({ name }) => name === check))
        throw new Error("検査項目が見つかりません");
      return temporary(async (path) => {
        await materialize(path, current.files);
        const { stdout } = await invoke(
          checker,
          ["witness", model, check, "--max-states", "200000"],
          path,
        );
        return JSON.parse(stdout);
      });
    },
  };
}
