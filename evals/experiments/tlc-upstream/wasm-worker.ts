import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { startWasmText } from "../usable/wasm-text.js";

const path = process.argv[2];
assert.ok(path);
const wasm = await startWasmText(path);
process.stdout.write(wasm.requestText(JSON.parse(readFileSync(0, "utf8"))));
