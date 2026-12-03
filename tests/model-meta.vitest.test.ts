import { test } from "vite-plus/test";
import { registerModelMetaContract } from "./model-meta-contract.js";

registerModelMetaContract((name, run) => {
  test(name, run);
});
