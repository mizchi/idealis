# TLA+ の仕様の `.ideal` 版（計画 0164 S5）

原本は `fixtures/` にあり、編集しない。比較は 2026-12-10、TLC ではなく rtlc（`idealis tlc`、`crates/idealis-cli`）で行った。この環境には Java の実行環境がなく、TLC は動かせなかった。rtlc で解析できない `THEOREM` の行だけを、作業用の写しから除いた。

| 原本                   | cfg                                                  | rtlc                                                         | `.ideal` 版                              |
| ---------------------- | ---------------------------------------------------- | ------------------------------------------------------------ | ---------------------------------------- |
| `die-hard/DieHard.tla` | `INVARIANT TypeOK`、`NotSolved`（作成）              | `NotSolved` violated、6手。`TypeOK` だけなら 16 状態、深さ 7 | `NotSolved expect violated`、6手、16状態 |
| `tcommit/TCommit.tla`  | 原本の `TCommit.cfg`（RM 8つ）                       | violation なし、6816 状態、深さ 16                           | 両方 holds、6816状態                     |
| `channel/Channel.tla`  | `Data = {d1, d2}`、`INVARIANT TypeInvariant`（作成） | violation なし、8 状態、深さ 1                               | holds、8状態                             |

書き直しで変えた形:

- DieHard の `Min` は、`update` の中の `if … then … else` に書いた。`.ideal` の `if` は値を返す式としては書けない。
- TCommit の `Decide(rm)` の二つの選言は、`DecideCommit` と `DecideAbort` の二つの操作に分けた。`canCommit`・`notCommitted` はガードに直接書いた。`derive` には条件式を書けない。`TCConsistent` は複数の束縛 `all rm1, rm2: RM` で書いた。
- Channel のレコード `chan` は三つの変数に、`{0, 1}` は `scope Int = 0..1` の `Nat` にした。

回帰試験: [`tla_rewrites.rs`](../../../../crates/idealis-check/tests/tla_rewrites.rs)。
