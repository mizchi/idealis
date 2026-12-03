# 標準入出力の Driver プロトコル

Wasm を埋め込めない言語 (PHP、Perl、Erlang など) の実装を、有限モデルと照合するための契約。照合・操作列の生成・縮小はホストの `idealis drive` (Rust) が持ち、各言語の Driver は「reset と step を受けて、観測を返す」だけを担当する。Driver は期待値を計算しない。モデルの遷移ロジックを Driver に書かない。

```
idealis drive ──(stdin, 1 行 1 JSON)──→ Driver プロセス ──→ 実装 (SUT)
      ↑ 照合 (idealis-core)         ←──(stdout, 1 行 1 JSON)──
      ↑ 生成・縮小 (idealis-connect)
```

## プロセス

- ホストは `--` 以降のコマンドを 1 回起動し、session の全 case で使い回す。case の境界では `reset` を送る。`reset` は SUT を初期状態へ完全に戻す責任を持つ。
- stdout はプロトコル専用。ログや診断は stderr に書く (ホストはそのまま stderr へ流す)。
- 1 行は UTF-8 の JSON 1 個で、改行を含まない。Driver は要求 1 行に対し、応答をちょうど 1 行返し、flush する。
- ホストは最後に `bye` を送って stdin を閉じる。Driver は `bye` に応答した後も EOF まで読み続け、EOF で終了コード 0 で終了する。
- 空行 (空白文字だけの行を含む) は無視し、応答しない。行末の CR は取り除いてよい。

## 要求 (ホスト → Driver)

| op      | フィールド                                                          | 応答                                        |
| ------- | ------------------------------------------------------------------- | ------------------------------------------- |
| `hello` | `protocol: "idealis.stdio-driver"`, `version: 1`, `model`: モデル名 | `{"ok":true,"version":1}`                   |
| `reset` | `case`: 0 始まりの case 番号                                        | `{"ok":true,"observation":<値>}` (初期観測) |
| `step`  | `case`, `index`: case 内の 0 始まり位置, `action`: <値>             | `{"ok":true,"observation":<値>}`            |
| `end`   | `case`                                                              | `{"ok":true}`。case の後始末をしてよい      |
| `bye`   | なし                                                                | `{"ok":true}`                               |

未知の op、JSON として読めない行、`protocol` または `version` が合わない `hello` には `{"ok":false,"error":"..."}` を返す。未知のフィールドは無視してよい。`step` の `action` が無い・portable value として不正なとき、callback が例外を投げたとき、callback の返り値が portable value として不正なときも `ok: false` にする (照合の失敗にしない)。`case` と `index` は診断用で、Driver は検査しなくてよい。`error` は人が読む 1 行の文字列で、形式は決めない (ホストは stderr に出すだけで解釈しない)。

## 失敗の応答

`{"ok":false,"error":"<message>"}` は**照合の失敗ではなく実行の失敗**を表す。ホストは session を止めて終了コード 2 を返す。実装が仕様と違う値を返したことは、`ok: true` の観測として返す。例外を観測にしたいときは、Driver が例外を観測値 (例: `{"type":"string","value":"error:timeout"}`) に写す。どの例外を観測に含めるかはモデルの側で決める。

## 値

action と observation は [portable value](portable-core.md#値とトレース) の tagged JSON。整数は十進文字列 (`{"type":"int","value":"42"}`)。`model-value` (モデル定数。名前は英字か `_` で始まり、英字・数字・`_` が続く) も同じ表現で受け渡す。各言語の adapter は、ネイティブ値との変換関数を提供する。record の field 順・set / map の順序はホストが正規化するので、Driver は順序を揃えなくてよい。

## `idealis drive`

```sh
idealis drive --model model.json [mode] [options] -- <command> [args...]
```

| mode                   | 内容                                                                                                                                                                                                         |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `--edge-cover` (既定)  | モデルの全遷移を 1 回ずつ通る操作列を作る (各遷移について、初期状態から遷移元への最短経路 + その遷移)。本数は初期状態から到達できる遷移の数と同じ。遷移が 1 本も無いモデルでは reset だけの case を 1 本流す |
| `--property`           | idealis-connect の生成器でランダムな長い操作列を作り、失敗したら同じ signature を保つ範囲で縮小する。`--seed` `--cases` `--min-length` `--max-length` で予算を決める                                         |
| `--replay <case.json>` | 保存した `idealis.test-case` の操作列を 1 回だけ流す                                                                                                                                                         |

- 各 case は 1 操作ずつ照合する。ホストは `reset` の後、モデルがその操作を実行できるときだけ `step` を送り、最初の不一致か、モデルが実行できない操作に当たった時点で `end` を送って case を終える。不一致の後の操作は Driver に送らない。
- signature は「失敗した位置の操作」(reset で失敗したら `reset`) の canonical JSON。256 バイトを超えるときは、その JSON の SHA-256 を `sha256:<16 進 64 桁>` で表す。
- 生成時の最短長は縮小にも効くので、失敗した場合は最短長 0 の同じグラフで縮め直す。縮め直しが失敗 (`failed`) を再現したときだけ、その結果を採る。
- `--timeout <ms>` (既定 30000) は Driver の応答 1 行ごとの待ち時間。超えたら Driver を kill して終了コード 2 にする。
- `--report <path>` と stdout に結果 JSON を書く。書くのは実行が判定に至ったとき、つまり終了コード 0 / 1 のときと、`--property` が `error` / `inconclusive` / `exhausted` で終わったとき (終了コード 2)。失敗時は縮小済みの反例 (`idealis.test-case`) と、確認実行で得た期待観測・実測観測を含む。モデル・プロトコル・Driver の失敗では結果 JSON を書かず、stderr にメッセージだけを出す。
- `--edge-cover` の結果 JSON は、遷移の総数 `transitions`、初期状態から到達できない遷移元を持つ遷移 `unreachable`、到達できる遷移のうち実行で通れなかった遷移 `unreached` (それぞれ `source` の状態 key と `action`) を含む。

終了コードは、全 case が matched / passed なら 0、mismatch / failed なら 1、モデル・プロトコル・Driver の失敗なら 2。

`invalid` (モデルで実行できない操作列) の扱いはモードで違う。

- `--edge-cover`: 非決定的なモデルでは、SUT が別の分岐を選ぶと目的の遷移の手前でモデルが操作を実行できなくなる。これは照合の失敗ではなく「その遷移に届かなかった」ことを表すので、`unreached` に記録して次の case へ進む。
- `--property`: 生成中の `invalid` は skip として数え、予算を使い切ったら status `exhausted` (終了コード 2) になる。縮小中の `invalid` な候補は捨てる。確認実行で反例が再現しなければ status `error` (reason `not-reproduced`、終了コード 2) になる。
- `--replay`: 保存した case をモデルが実行できないので、終了コード 2 にする。

## 対象外

- 並行履歴 (invoke / return の event)。逐次の reset / step だけを扱う。
- SUT の時計・乱数・I/O の制御。必要なら Driver が自分で注入し、操作としてモデルへ明示する。
- Driver プロセスの crash からの復旧。応答が途切れたら (EOF、または `--timeout` 超過) 失敗 (終了コード 2) にする。`bye` が失敗したときと、Driver が 0 以外の終了コードで終わったときも、判定に関わらず終了コード 2 にする。
