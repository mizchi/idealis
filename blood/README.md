# Blood で書いた SMT ソルバーと TLA+ の検査器

`crates/rusmt`（SMT）、`crates/rtla`（TLA+ の構文解析）、`crates/rtlc`（安全性の検査）と同じ働きをするものを [Blood](https://github.com/anomalyco/blood) で書いた試作。crate の代わりではなく、CI も公開もしない。経緯と計測は [plan 0185](../evals/plans/0185-blood-port.md) と [記録](../evals/iterations/0185-blood-port.md)、比較のプログラムは [evals/experiments/blood-port](../evals/experiments/blood-port/README.md) にある。

| パッケージ | 中身                                                                                                              | Rust 版との関係                                                  |
| ---------- | ----------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------- |
| `smt/`     | SMT-LIB の一部。差分論理、分岐の探索、CDCL、線形整数算術、`push`・`pop`・`check-sat-assuming`、JSONL のプロトコル | 移植。探索の順序まで同じで、応答は統計とモデルも含めて同じになる |
| `tla/`     | TLA+ のモジュールと `.cfg` の構文解析。JSONL のプロトコル                                                         | 移植。同じ構文木を同じ JSON で出す                               |
| `tlc/`     | 初期状態・次状態・invariant・`[][A]_v`・制約・デッドロックを幅優先探索で検査する                                  | 書き直し。IR・JIT・並列・活性・縮約は写していない                |
| `jsonl/`   | JSON の文字列と、1行ごとに応答する入出力                                                                          | —                                                                |

`tlc/` の値の持ち方と式の評価は [vjeux/stlaplus](https://github.com/vjeux/stlaplus)（TLC の Java を Blood に移したもの）を設計の参考にした。コードは取り込んでいない。

## 使い方

Blood v0.0.22 が要る。

```sh
just blood-build # blood/bin/{smt,tla,tlc}
just blood-test  # 型と所有権の検査、単体テスト
```

```sh
printf '%s\n' '{"kind":"expression","source":"a + b * c"}' | blood/bin/tla
blood/bin/tlc -config MODEL.cfg MODEL.tla
```

`smt` と `tla` は標準入力の1行ごとに1行を返す。形式は `rusmt` と `rtla` と同じ。`tlc` は `idealis tlc` と同じ形で出力し、終了コードも同じ（合格 0、ASSUME 10、デッドロック 11、invariant 12、性質 13、それ以外 255）。

## 対応していないもの

どれもエラーで終わり、合格にはならない。

- `smt`: 結果のキャッシュ（`*-incremental`・`cache-*`）。線形整数算術と CDCL はプロトコルに入口がなく（Rust 版も同じ）、比較用の要求から呼ぶ。
- `tla`: 証明（`PROOF`・`BY`・`<1>`）。
- `tlc`:
  - 活性。`[]`・`<>`・`~>` を含む性質は、`[]P` と `[][A]_v` とその連言だけを検査する。`SPECIFICATION` の公平性は安全性に影響しないので読み飛ばす。
  - `INSTANCE`（標準モジュールを引数なしで取り込む形を除く）、入れ子のモジュール、`Naturals`・`Integers`・`Sequences`・`FiniteSets`・`TLC` 以外の標準モジュール。
  - `SYMMETRY`・`VIEW`・`ALIAS`・`POSTCONDITION`、並列の探索、simulation。
  - 範囲のない `CHOOSE`、文字列への列の演算、文字列やレコードの候補が2つ以上ある `CHOOSE`（TLC の選び方は文字列が現れた順によるため）、組のパターンで受ける再帰関数、次状態の `ENABLED`。
- 上限は状態 100,000、深さ 1,000、評価する項 1,000,000,000。評価の入れ子は、起動時に得たネイティブのスタック（Linux では 256 MiB まで求める）を1段 8 KiB で割った数まで。どれも超えたら `budget` のエラーになる。

## 書き方

- 共有は参照カウントでなく、配列（arena）と番号で表す。構文木・論理式・項はどれも `Vec` の中にあり、`Ref` という番号で指す。Blood は GC も暗黙の複製もないので、Rust 版の `Arc` をそのまま写すと複製になる。
- `tlc` の値は64ビット1語。集合と関数は1つのヒープに1度だけ置く（hash-consing）ので、等しいかどうかは番号の比較で済む。状態は値の並びで、状態の表も同じ番号を比べる。
- 引数は使われるまで評価しない。値が状態や次状態によるかを評価しながら調べ、よらないものは使い回す。

Blood 0.0.22 で気づいたこと:

- `blood fmt` はまだない。
- `blood lint` の `needless_clone` が `tlc/resolve.blood` の2か所で外せと言う `.clone()` は、外すと所有権の検査が `view_escapes` で拒否する。
- 文字列の中の `$$` は `$` 1文字を表す。`$$` という2文字は `r"$$"` と書く。
- ネイティブのスタックがあふれると SIGSEGV で落ちる。入れ子の深さを自分で数えて止める必要がある。
