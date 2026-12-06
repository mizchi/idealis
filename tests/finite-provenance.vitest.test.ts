import { test } from "vite-plus/test";
import { registerFiniteProvenanceContract } from "./finite-provenance-contract.js";

registerFiniteProvenanceContract((name, run) => {
  test(name, run);
});
