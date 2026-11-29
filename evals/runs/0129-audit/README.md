# 0129-audit

Audit record of the evaluation of iteration 0129 (plan `0129-work-width`, final sha256 63cda3191c703f4efeee0971edefa0181eeff3e61e310b22baa9056c47f71136; at the start 158378cf639f288bc192f6b7469a19ef00ad158f0a6444ed1e2e1afa7209b0cc, changed by the section 評価の途中で見つけた条件の変更). Host paths are replaced by placeholders (`<after>` the worktree, `<before>` a clean checkout of 39f7fbfb5, `<scratch>` the private working directory, `<mise>`, `<home>`, `<user>`).

`commands.tsv` lists every measured command with start, end, load average at start, exit code, outcome, peak RSS of the process tree (KiB) and wall seconds. Every command ran under `run.py` (RSS cap 8 GiB, disk floor 25 GiB). `drivers/` holds the shell drivers. `reduced.json` lists the raw logs that are not committed, with sizes and digests. Runs: `0129-red`, `0129-tlc`, `0129-release`, `0129-faults`, `0129-paths`, `0129-corpus`, `0129-corpus-summary`, `0129-temporal-parity`, `0129-kernel`, `0129-kernel-summary`, `0129-safety`, `0129-usable`, `0129-evaluate`, `0129-loop-development`, `0129-loop-confirmation`.

Failed or superseded attempts (all kept in `commands.tsv` and the log index):
- `fault-none-build-ts` (first): `pnpm exec` in the scratch tree re-linked the worktree's `node_modules`; the links were restored with `pnpm install --offline --frozen-lockfile` and the scratch tree now calls the binaries directly. A second attempt was interrupted while building and discarded.
- `freeze-before` (first): the bench binary was not in `release/deps`; copied there, rerun as `freeze-before-r2`.
- `kernel-0129-kernel` (first): binary-name argument missing, no output; rerun as `kernel-0129-kernel-r2`.
- `temporal-parity` (first): a symlink in the worktree broke `git ls-files` (EISDIR); symlink removed, rerun as `temporal-parity-r2`.
- `s-check`, `s-compiler-test`, `s-portable-test`: failed before the plan changes (formatting of `backend.ts`, one `u32` in `rtla-compiler/tests/partial_order.rs`); rerun as `t-*`.
- `t-usable-eval`, `t-usable-replay`: `.artifacts/packages/consumer-result.json` was missing; `just package` created it; rerun as `t-usable-eval-r2`, `t-usable-replay-r2`. The failed run directory is not committed.
- Faults: the `-r1` results of F7, F8, F8b were invalid (stale binaries); `-r2` to `-r4` are the valid ones (see `../0129-faults/summary.md`).
