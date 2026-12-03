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
| `run`   | `case`, `processes`: action の配列の配列 (論理 process ごとに 1 本) | `{"ok":true,"events":[<event>...]}`         |
| `end`   | `case`                                                              | `{"ok":true}`。case の後始末をしてよい      |
| `bye`   | なし                                                                | `{"ok":true}`                               |

`run` は `--concurrent` のときだけ送る ([並行実行](#並行実行---concurrent))。対応しない Driver は未知の op として `ok: false` を返せばよい。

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
| `--concurrent`         | 複数の論理 process の操作列を Driver に同時に実行させ、記録した invoke / return の履歴が線形化可能かを調べる。`--processes` `--length` `--seed` `--cases` `--max-nodes` で予算を決める                       |

- 各 case は 1 操作ずつ照合する。ホストは `reset` の後、モデルがその操作を実行できるときだけ `step` を送り、最初の不一致か、モデルが実行できない操作に当たった時点で `end` を送って case を終える。不一致の後の操作は Driver に送らない。
- signature は「失敗した位置の操作」(reset で失敗したら `reset`) の canonical JSON。256 バイトを超えるときは、その JSON の SHA-256 を `sha256:<16 進 64 桁>` で表す。
- 生成時の最短長は縮小にも効くので、失敗した場合は最短長 0 の同じグラフで縮め直す。縮め直しが失敗 (`failed`) を再現したときだけ、その結果を採る。
- `--property` の構造の上限は `--max-actions` (case の操作数と `--max-length` の上限、既定 128)、`--max-cases` (既定 256)、`--max-states` (既定 1024)、`--max-transitions` (既定 10000)、`--max-trial-bytes` (既定 16 MiB) で変えられる。0 と固定の上限 (4096 / 65536 / 1048576 / 4194304 / 256 MiB) を超える値は終了コード 2。上限に当たったときは結果 JSON を書かず、`maxActions` などの上限の名前・設定値・実際の値・変更するオプションを stderr に出して終了コード 2 にする。例えば 200 手の列は `--max-length 200 --max-actions 200` で生成する。[上限の一覧](../crates/idealis-connect/README.md#上限)
- `--timeout <ms>` (既定 30000) は Driver の応答 1 行ごとの待ち時間。超えたら Driver を kill して終了コード 2 にする。
- `--report <path>` と stdout に結果 JSON を書く。書くのは実行が判定に至ったとき、つまり終了コード 0 / 1 のときと、`--property` が `error` / `inconclusive` / `exhausted` で、`--concurrent` が `inconclusive` で終わったとき (終了コード 2)。失敗時は縮小済みの反例 (`idealis.test-case`) と、確認実行で得た期待観測・実測観測を含む。モデル・プロトコル・Driver の失敗では結果 JSON を書かず、stderr にメッセージだけを出す。
- `--edge-cover` の結果 JSON は、遷移の総数 `transitions`、初期状態から到達できない遷移元を持つ遷移 `unreachable`、到達できる遷移のうち実行で通れなかった遷移 `unreached` (それぞれ `source` の状態 key と `action`) を含む。

終了コードは、全 case が matched / passed / linearizable なら 0、mismatch / failed / not-linearizable なら 1、モデル・プロトコル・Driver の失敗なら 2。

`invalid` (モデルで実行できない操作列) の扱いはモードで違う。

- `--edge-cover`: 非決定的なモデルでは、SUT が別の分岐を選ぶと目的の遷移の手前でモデルが操作を実行できなくなる。これは照合の失敗ではなく「その遷移に届かなかった」ことを表すので、`unreached` に記録して次の case へ進む。
- `--property`: 生成中の `invalid` は skip として数え、予算を使い切ったら status `exhausted` (終了コード 2) になる。縮小中の `invalid` な候補は捨てる。確認実行で反例が再現しなければ status `error` (reason `not-reproduced`、終了コード 2) になる。
- `--replay`: 保存した case をモデルが実行できないので、終了コード 2 にする。

## 並行実行 (`--concurrent`)

```sh
idealis drive --model frequency-cap.json --concurrent --processes 3 --length 3 --seed 1 --cases 64 -- php driver.php
```

上限 2 の frequency cap に同時に N 本の request が来て N 本とも served になる、のような競合を、有限モデルに対する線形化可能性として調べる。照合は idealis-core の `check_concurrent` ([非同期履歴](async-history.md)) をそのまま使う。

1 case の流れは `reset` → `run` → `end`。ホストは case ごとに `--processes` 本 × `--length` 個の action を選び、`run` で一度に渡す。

```json
{"op":"run","case":0,"processes":[[{"type":"string","value":"request"},{"type":"string","value":"read"}],[{"type":"string","value":"request"}]]}
```

Driver は各 process の action 列を、process どうしは同時に、process の中では順に 1 つずつ実行し、全部終わってから event の一覧を 1 行で返す。

```json
{"ok":true,"events":[
  {"process":0,"index":0,"kind":"invoke","at":"1043"},
  {"process":1,"index":0,"kind":"invoke","at":"1051"},
  {"process":0,"index":0,"kind":"return","at":"1210","observation":{"type":"string","value":"served"}},
  ...
]}
```

| フィールド    | 内容                                                                                                    |
| ------------- | ------------------------------------------------------------------------------------------------------- |
| `process`     | `processes` の位置 (0 始まり)                                                                           |
| `index`       | その process の action 列の位置 (0 始まり)                                                              |
| `kind`        | `invoke` (SUT を呼ぶ直前) か `return` (応答を受け取った直後)                                            |
| `at`          | 全 process で共有する単調時計の値。十進の整数文字列 (負でもよい)。単位は問わないが、1 回の run で揃える |
| `observation` | `return` だけ。step と同じ portable value                                                               |

- 各 action に invoke と return がちょうど 1 つずつ要る。return の `at` は invoke 以上、同じ process の次の invoke は前の return 以上。event の並び順は問わない (ホストが `at` で並べ替える)。
- ホストは `at` の昇順に並べ、同時刻なら invoke を return より先に置く (時刻が同じ操作は重なっていたものとして扱う。誤検出の側に倒さない)。id `p<process>.<index>` の `modelt.concurrent-history` に組み立てて検査する。`reset` の観測が履歴の initial になる。
- 時計は「invoke の時刻 ≤ 実際の呼び出し開始」「実際の応答 ≤ return の時刻」を守れば、どの process で読んでもよい。同じマシンの `CLOCK_MONOTONIC` 系 (Perl `Time::HiRes::clock_gettime(CLOCK_MONOTONIC)`、PHP `hrtime(true)`、Erlang `erlang:monotonic_time()`) は fork した OS プロセス間・Erlang プロセス間で共有できる。JS (Node) の adapter は単一スレッドの協調スケジューラで process を async 関数として動かし、invoke / return のたびに 1 進む Driver 内の論理時計を使う ([adapters/js](../adapters/js/README.md#並行実行と協調スケジューラ))。複数マシンの時計を混ぜるのは対象外。event をメッセージの到着順で並べるのは不可 (遅れて届いた invoke が、実際より後に始まったように見える)。
- process の実体は言語に任せる。Perl は fork、PHP は `pcntl_fork` (pcntl と posix 拡張が必要。無い環境では `proc_open` した worker でもよい)、Erlang は spawn、JS は同じ event loop 上の async 関数 (await の点を seed つきの scheduler が 1 つずつ開ける)。SUT の状態はそれらの間で共有されている必要がある (ファイル、DB、サーバー、登録済みプロセスなど)。各 adapter は fork / spawn して event を集める helper を持つ。
- 不正な event (欠け、重複、範囲外、時刻の逆転、portable value でない観測) は Driver の失敗として終了コード 2。

`--concurrent` は、モデルの到達可能な全状態で、到達可能な遷移に現れる全 action が実行できることを要求する (満たさなければ実行前に終了コード 2)。各 process は状態を見ずに action を選ぶので、ある状態で無効な action を含むモデルでは、正しい SUT も線形化不能に見えてしまうため。action は seed から決まる xorshift32 で、その action 集合から一様に選ぶ。

- 全 case が `linearizable` なら終了コード 0。`not-linearizable` が出たらその場で止めて 1。checker が `--max-nodes` (既定 100000) を使い切ったら `inconclusive` で 2。結果 JSON には `status`、実行した `cases`、失敗時の `counterexample` (`processes`、記録した `history`、`explored`) を書く。`history` はそのまま `check_concurrent` / Go の `CheckHistoryJSON` に渡せる。
- 反例は縮小しない。競合の再現はタイミング次第で、同じ操作列を流しても再現するとは限らず、idealis-connect の縮小器は逐次の操作列しか扱わないため。`--processes` と `--length` を小さくして seed を回すのが実質の縮小になる。
- 競合の検出は確率的。結果は「この実行で観測した履歴」についての判定で、`linearizable` は競合が無いことの証明ではない。検出率は Driver が process を揃えて走らせるか (各 adapter の helper は全員が揃ってから一斉に始める) と、競合窓の幅に依存する。各 adapter の frequency cap 例 (`--processes 3 --length 3`、競合窓 2ms) を macOS で `--cases 1`、seed 1〜200 で流したときの 1 case あたりの検出率は Perl 174/200、PHP 175/200、Erlang 177/200 (約 87%)。各 adapter の `test.sh` は既定の 64 case で回すので、独立と見なした見逃し確率は 0.13^64 程度で無視できる。正しい版は 64 case × 30 seed で誤検出 0 (lock があれば判定は時刻に依らないため、誤検出は起きない)。
- `--timeout` は `run` の応答 1 行にもそのまま効くので、全 process の実行時間が収まる値にする。

## 照合の判別力

照合が壊したモデルを拒むかは `idealis mutate run <model> [drive の選択肢] -- <command>` で数える。[モデルの変異体と照合の判別力](model-mutants.md)。

## 対象外

- 縮小と保存 case の再生 (`--replay`) は逐次の操作列だけ。並行の反例は履歴 JSON として残る。
- invoke 後に応答を得られなかった操作 (`unknown` / `fail` / `cancel`)。core の checker は扱えるが、`run` の event では表せない。
- ホストからの process の schedule の制御。interleaving は Driver (OS / VM、JS adapter では Driver 内の scheduler) に任せ、記録した時刻で判定する。
- SUT の時計・乱数・I/O の制御。必要なら Driver が自分で注入し、操作としてモデルへ明示する。
- Driver プロセスの crash からの復旧。応答が途切れたら (EOF、または `--timeout` 超過) 失敗 (終了コード 2) にする。`bye` が失敗したときと、Driver が 0 以外の終了コードで終わったときも、判定に関わらず終了コード 2 にする。
