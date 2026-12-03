import { test } from "vite-plus/test";
import { registerFiniteArtifactContract } from "./finite-artifact-contract.js";

registerFiniteArtifactContract((name, run) => {
  test(name, run);
});
