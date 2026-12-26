# 言語の核と検査器の拡張

`.ideal` の言語が約束するのは、型検査を通ったモデル（核）の意味です。どの検査器がどの問いに答えるかは、核の上の約束として次のように決めます。文法は [`.ideal` の文法](grammar.md)、意味は [核の意味論](kernel-semantics.md) にあります。

この文書の表は、`examples/` と `fixtures/` のすべてのモデルについて各検査器が拒否した理由を集めた結果と一致します。表にない理由で拒否したとき、または表の行に当たるモデルが1つもなくなったとき、[回帰試験](../crates/idealis-check/tests/language_core.rs)が失敗します。検査器の対応を広げたり狭めたりしたら、この文書も直します。

## 核

核は、型検査を通ったモデルのすべてです。核の問いには次の3つの検査器が答えます。どれも探索の範囲（`scope`）の中で状態を列挙し、完全な答え（`complete`）を返します。

| 検査器      | 答えない場合                                                                                                                     | 分類                                      |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| `explicit`  | TLA+ の値を具体化する上限を超える                                                                                                | `size`                                    |
| `reference` | 時相の性質（状態の性質だけに答える）                                                                                             | `temporal`                                |
| `rprob`     | 空でないと示されていない集合からの `choose`、宇宙の原子が上限（64）を超える、`scope Int` の外の整数を含みうる集合の `max`・`min` | `choose-may-be-empty`、`size`、`extremum` |

- `explicit` は構文の上で拒否するものがなく、拒否は大きさだけです。核のすべての問いに、時相の性質も含めて答えます。
- `reference` は時相の性質のほか、最初の値を `init`・`fact` が決めない関係の候補が20組（`--limit pairs` で24まで）を超えるモデルを拒否します。値を1つずつ試すためで、`examples/` と `fixtures/` にこの例はありません。
- `rprob` は時相の性質と `always reachable` にも答えます。`set`・`some` の関係の最初の値が決まらないときの上限は、`reference` と同じです。

### 範囲の外の整数を含みうる引数の範囲

引数の範囲 `d: S` が `scope Int` の外の整数を含みうるモデルには、どの検査器も答えません（`domain-outside-scope`、#321）。範囲をガード `d in S` として読むと範囲外の値が黙って落ちるため、答えずに知らせます。これは `sat` を含むすべての検査器に共通の規則です。

### 空の集合からの `choose`

空の集合からの `choose` は評価エラーです。`reference` と `explicit` は、そこへ至る実行を誤りとして報告します。`rprob` と SAT は評価エラーを報告できないため、集合が空でないことがガードなどで示されているときだけ答えます（`choose-may-be-empty`）。

これは核の規則で、型の規則ではありません。空になりうる `choose` を型検査で拒否すると、評価エラーを確かめるモデル（`fixtures/choose/empty-update.ideal` など）が書けなくなるためです。2026-12-21 の時点で、`examples/` に空でないと示されていない `choose` はなく、該当するのは `fixtures/choose/` の 14 ファイルだけです。

## SAT の拡張

`sat` は、原子と関係の断片を Alloy に下ろして範囲つきの答え（`bounded`）を返す拡張です。核のうち次のものは、この断片の外にあるので答えません。

| 構成                                                    | 分類                  |
| ------------------------------------------------------- | --------------------- |
| 列と payload を持つ variant                             | `sequences`           |
| record（値の意味論）                                    | `records`             |
| `until`・`unless` 以外の時相の性質                      | `temporal`            |
| `deadlock`                                              | `deadlock`            |
| `always reachable`                                      | `always-reachable`    |
| 整数の `max`・`min`                                     | `extremum`            |
| 割り算と余り（`/`・`%`）                                | `division`            |
| 範囲の`entity`（`entity X = lo..hi`）                   | `range-sorts`         |
| `fold`                                                  | `fold`                |
| 空でないと示されていない `choose`、sort からの `choose` | `choose-may-be-empty` |

ほかに、Alloy の宣言数・原子と tuple の数・整数の幅の上限を超えるモデルにも答えません（`size`）。enum の値は1つずつ宣言に数え、`entity`・enum・整数の原子は合わせて63個までです。

整数は断片に入ります。ralloy の整数の幅に収まる範囲で下ろします。

## 外部の検査器

TLC と Apalache への経路（`safety-tlc` など）は、この表の外です。対応する TLA+ の範囲は [`crates/rtla-compiler/SUPPORT.md`](../crates/rtla-compiler/SUPPORT.md) などの crate ごとの記録にあります。
