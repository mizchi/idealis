import { test } from "vite-plus/test";
import { registerFiniteColumnarContract } from "./finite-columnar-contract.js";

registerFiniteColumnarContract((name, run) => {
  test(name, run);
});
