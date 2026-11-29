import { writeFileSync } from "node:fs";
import {
  boundaryCells,
  exclusionCells,
  layerCells,
  parallelCell,
  refusalCells,
  sharingCells,
  sharingWork,
} from "./sources.js";

const [output] = process.argv.slice(2);
if (output === undefined) throw new Error("usage: output");
const cases = [
  ...[...layerCells, ...boundaryCells].map((cell) => ({
    name: `layers ${cell.label}`,
    ...cell.input,
  })),
  ...refusalCells.map((cell) => ({
    name: `refusal ${cell.label}`,
    ...cell.input,
  })),
  ...sharingCells.map(([depth]) => ({
    name: `sharing-work-${depth}`,
    ...sharingWork(depth),
  })),
  { name: "parallel-layers-14", ...parallelCell.input },
  ...exclusionCells.map((cell) => ({ name: cell.name, ...cell.input })),
];
const seen = new Set<string>();
for (const entry of cases) {
  if (seen.has(entry.name)) throw new Error(`duplicate ${entry.name}`);
  seen.add(entry.name);
}
writeFileSync(output, `${JSON.stringify(cases, null, 1)}\n`, { flag: "wx" });
console.log(`wrote ${output}: ${cases.length}`);
