// Reads one request on each line and answers with the sum of the input.
import { createInterface } from "node:readline";

console.log(JSON.stringify({ ready: true }));
for await (const line of createInterface({ input: process.stdin })) {
  const { id, input } = JSON.parse(line);
  const start = process.hrtime.bigint();
  const value = input.reduce((sum, number) => sum + number, 0);
  const elapsed_ns = Number(process.hrtime.bigint() - start);
  console.log(
    JSON.stringify({ id, observation: { kind: "value", value }, elapsed_ns }),
  );
}
