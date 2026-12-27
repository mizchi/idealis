import { readdir, readFile, writeFile } from "node:fs/promises";
import { resolve } from "node:path";

const pkg = JSON.parse(await readFile("packages/idealis/package.json", "utf8"));
const workspace = JSON.parse(await readFile("package.json", "utf8"));
if (workspace.version !== pkg.version)
  throw new Error("Workspace and npm package versions differ");
const tag = process.argv[2];
if (tag !== `v${pkg.version}`)
  throw new Error("Release tag and package version differ");
for (const crate of await readdir("crates", { withFileTypes: true })) {
  if (!crate.isDirectory()) continue;
  const name = crate.name;
  const cargo = await readFile(`crates/${name}/Cargo.toml`, "utf8");
  const fields = cargo.split(/^\[package\]\s*$/m)[1]?.split(/^\[/m, 1)[0];
  const version = fields?.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
  if (version !== pkg.version)
    throw new Error(`${name} and npm versions differ`);
}
if (process.argv[3] === "--prepare") {
  const directory = resolve(".artifacts/packages");
  const tarball = resolve(directory, `mizchi-idealis-${pkg.version}.tgz`);
  const changelog = await readFile("CHANGELOG.md", "utf8");
  const section = changelog.split("\n## ").find((entry) => {
    const [heading = ""] = entry.split("\n", 1);
    return heading === pkg.version || heading.startsWith(`${pkg.version} (`);
  });
  if (!section) throw new Error(`Missing changelog for ${tag}`);
  const summary = await readFile(`.github/releases/${tag}.md`, "utf8");
  if (!summary.trim()) throw new Error(`Missing release summary for ${tag}`);
  const [, ...changeLines] = section.split("\n");
  const changes = changeLines.join("\n").trim();
  if (!changes) throw new Error(`Empty changelog for ${tag}`);
  await Promise.all(
    [
      tarball,
      resolve(directory, `idealis-core-${pkg.version}.crate`),
      resolve(directory, `roracle-${pkg.version}.crate`),
      resolve(directory, `rtlc-${pkg.version}.crate`),
      resolve(directory, `rtla-${pkg.version}.crate`),
      resolve(directory, `rtla-compiler-${pkg.version}.crate`),
      resolve(directory, `rusmt-${pkg.version}.crate`),
      resolve(directory, `ralloy-${pkg.version}.crate`),
      resolve(directory, "ralloy.wasm"),
      resolve(directory, `idealis-connect-${pkg.version}.crate`),
      resolve(directory, `idealis-cli-${pkg.version}.crate`),
      resolve(directory, "idealis-connect.wasm"),
      resolve(directory, "idealis-connect-manifest.json"),
      resolve(directory, "roracle.wasm"),
      resolve(directory, "roracle-manifest.json"),
      resolve(directory, "ralloy-manifest.json"),
      resolve(directory, "rusmt.wasm"),
      resolve(directory, "rusmt-manifest.json"),
      resolve(directory, "rtla.wasm"),
      resolve(directory, "rtla-manifest.json"),
      resolve(directory, "idealis-core.wasm"),
      resolve(directory, "wasm-manifest.json"),
    ].map((path) => readFile(path)),
  );
  await writeFile(
    resolve(directory, "release-notes.md"),
    `${summary.trim()}\n\n## Changes\n\n${changes}\n`,
  );
  console.log(`Release notes and artifacts verified: ${tag}`);
} else console.log(`Release metadata verified: ${tag}`);
