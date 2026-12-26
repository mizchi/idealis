# Idealis 文法チートシート

文法の正本は [`.ideal` の文法](../../docs/grammar.md)（EBNF）。この文書は書き方と読み方の例を集める。

ドメイン、用語、ルールと検査の接続は [ドメイン仕様と検証](../../docs/specification.md) を参照。

## 目的からコマンドを選ぶ

リポジトリのルートで `cargo build --locked --manifest-path crates/idealis-check/Cargo.toml` を実行する。下の `idealis-check` は `crates/idealis-check/target/debug/idealis-check`。

| やりたいこと                                 | 実行するコマンド                                                                                                                                                                                |
| -------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 性質を一つ検査する                           | `idealis-check model.ideal --question 名前`                                                                                                                                                     |
| 性質ごとに使える検査器を事前に調べる         | `idealis-check capabilities model.ideal`。[対応範囲の見方](../idealis-check/README.md#see-available-checkers-before-searching)                                                                  |
| CI で期待した判定を検査する                  | `idealis-check model.ideal --question 名前 --expect holds`。[終了コードと探索範囲](../idealis-check/README.md#check-an-expected-verdict-in-ci)                                                  |
| 操作と引数が一度でも有効になるか調べる       | `idealis-check dead-code model.ideal --instances 操作名`                                                                                                                                        |
| モデル全体の操作と更新分岐を点検する         | `idealis-check coverage model.ideal`。[判定と終了コード](../idealis-check/README.md#audit-reachability-across-a-model)                                                                          |
| モデル全体の引数の組も点検する               | `idealis-check coverage model.ideal --instances`。[集計と上限](../idealis-check/README.md#audit-reachability-across-a-model)                                                                    |
| 完了前に実行できる操作が尽きるか調べる       | `idealis-check deadlock model.ideal --unless 完了条件`。完了条件は `reachable` の名前。[ロックの例](../idealis-check/README.md#find-a-state-with-no-enabled-operation)                          |
| 完了前の停止を構成ごとに検査する             | モデルに `deadlock 名前 unless { 完了条件 }` を書く。[停止の性質](#停止の性質)                                                                                                                  |
| どの状態からも、まだ完了できるか検査する     | モデルに `always reachable 名前 { 完了条件 }` を書く。扉ごと、依頼ごとに問うなら `always reachable 名前(d: Door) { … }`。[行ける道が残っているか](#行ける道が残っているか)                      |
| 待機確認はできるが状態が進まないか調べる     | `idealis-check deadlock model.ideal --unless 完了条件 --ignore-stutter`。[再利用バリア](../../examples/model-patterns/worker-barrier/reuse.ideal)                                               |
| 違反や到達の操作列を取り出す                 | `idealis-check witness model.ideal 名前`。`--states` で各手の後の状態と変わった変数を加える                                                                                                     |
| 前後条件を満たす操作までの経路を探す         | `idealis-check witness-step model.ideal 操作名 '前後条件'`。[記述例](../idealis-check/README.md#find-a-step-satisfying-a-predicate)                                                             |
| 更新の各分岐に到達する経路を調べる           | `idealis-check branches model.ideal 操作名`。ソースか、分岐マップ付きの IR を使う。[応答の見方](../idealis-check/README.md#find-paths-through-conditional-updates)                              |
| 操作を実行する前にモデル上の合法性を調べる   | `idealis-check validate model.ideal input.json`。[入力形式](../idealis-check/README.md#validate-before-running-a-command)                                                                       |
| 用語、型、テストの境界ケースを得る           | `idealis-check generate model.ideal glossary`、`typescript`・`rust`・`go`・`moonbit`、`pbt-cases`。[注文・決済の手順](../../examples/model-patterns/checkout/README.md)                         |
| 実装で観測した途中状態を保存して再照合する   | `idealis-check record-itf` と `idealis-check replay-itf`。[ITF の保存と再生](../../examples/model-patterns/checkout/README.md#itf-ファイルから再照合する)                                       |
| 同じ到達状態を独立した Lean の命題で検査する | `idealis-check lean-oracle model.ideal Oracle.lean`。[注文モデルの命題と実行例](../../examples/model-patterns/checkout/README.md#lean-で状態を検査する)                                         |
| 同じ観測を返す二つの操作列を探す             | `idealis-check observation-pair model.ideal request.json`。[入力と出力](../idealis-check/README.md#finding-a-pair-of-indistinguishable-snapshots)                                               |
| 内部操作を省いて公開イベントを照合する       | `observation-pair` の要求 JSON に `silent` や条件付きの `emit` を指定する。[通知の例](../idealis-check/README.md#finding-a-pair-of-indistinguishable-snapshots)                                 |
| 構成が読むファイルと部品の接続を調べる       | `idealis-check outline model.project.ideal`。[部品の定義と接続](#同じ部品を二度つなぐ)                                                                                                          |
| 接続先で部品の仮定・保証・到達条件を調べる   | `idealis-check contracts model.project.ideal`。[保存と配信の接続例](../../examples/model-patterns/offline-merge/two-stores/README.md)                                                           |
| 規則から関連するモデル検査と反例を引く       | `idealis-check traceability spec.json --rule 規則ID`。検査名から引く場合は `--check モデルパス 検査名`。[規則と検査を引く](../idealis-check/README.md#follow-a-rule-to-its-checks-and-back)     |
| 実際の画面・Node.js・ストアの観測を照合する  | `@mizchi/idealis/patterns` の環境別アダプターと `recordReplay` を使う。[パターンを接続する](../../docs/model-patterns.md)                                                                       |
| 外部検査器の経路や時相反例を再生する         | `idealis-check checker-request model.ideal 名前` と `idealis-check checker-verify request.json reply.json`。[証拠の交換](../idealis-check/README.md#exchange-evidence-with-an-external-checker) |

探索結果の `unknown` は未確定で、`bounded` は指定スコープ内の結果。通常のモデル検査で判定を扱う場合は JSON の `verdict` と `coverage` を確認する。`idealis-check --help` でコマンドと生成先を確認できる。[idealis-check の判定と診断](../idealis-check/README.md)

`--checker all` を使ったときは、問いごとに `answers` と `unsupported` を確認する。たとえば注文の進行性は `idealis-check checkout.ideal --question OrderDecides --checker rprob` で検査できる。到達経路は `witness --checker rprob`、時相の反例は通常の判定でも `answers[].lasso` に、SAT の反例の操作列は `answers[].trace` に出る。[経路の取り出し方](../idealis-check/README.md#witnesses-for-replay)

`coverage` の結果では、全体の `status` と、操作の `coverage`、分岐の `branchCoverage`、引数の `instanceCoverage` を確認する。引数一覧の上限を超えたときは `partial`、集計対象外の条件式は `excluded` に現れる。[到達性の仕様](../idealis-check/README.md#audit-reachability-across-a-model)

`idealis-check witness model.ideal Scope --checker rprob` で、整数の保存がスコープを外れるまでの操作列と、範囲外の値を含む終状態を取得できる。[経路の取り出し方](../idealis-check/README.md#witnesses-for-replay)

`capabilities` の `scopeWitness` で組み込み診断名 `Scope` と対応する検査器を確認できる。参照評価器を使う場合は `idealis-check witness model.ideal Scope`。対応可否を表示する段階では、スコープ逸脱の有無は探索しない。

`witness` は既定で参照評価器を使う。明示的に選べるのは `--checker rprob`。`witness` が返すモデルの経路は、`reachableScenario` などを通して実装に渡せる。`record-itf` の入力は設定・初期状態・操作列と、初期時点から各ステップまでの実装観測を含む記録。TypeScript の場合は `recordReplay` でその観測を取り、`toReplayItf` で保存できる。[自動保存の規則から再生まで](../../examples/model-patterns/autosave/README.md) · [実装に接続する手順](../../docs/model-patterns.md)

型検査済みのモデルを保存するには、`idealis-check generate model.ideal ir > model.json` とする。`witness` や `validate` はこの `.json` ファイルを読める。複数のソース断片を指定する `.project.ideal` はプロジェクト定義に使う。[JSON IR](../idealis-check/README.md)

IR から更新の分岐を調べる場合は、同じソースから `idealis-check generate model.ideal branch-map > branches.json` を実行し、`coverage` や `branches` に `--branch-map branches.json` を渡す。[分岐マップの手順](../idealis-check/README.md#carry-branch-diagnostics-alongside-the-ir)

`let status = if { … } then … else …` が代入式の値として使われるときは、`branches` の `binding` に `status` が出る。実際にその値を使った操作までの経路を腕ごとに確認できる。分割ダウンロードの `request` が例。[範囲応答のモデル](../../examples/model-patterns/cache-refresh/range-assembly.ideal)

代入で組み立てるレコードのフィールドに `if` を直接書いても、その位置に診断が出る。無効な更新や、選ばれなかった外側の分岐はそのフィールドの到達に数えない。条件式の述語内で評価する値は集計の対象外。

操作内の特定の枝を見たいときは、前後条件を指定する。たとえば注文・決済で承認済みの要求を再送する経路は次の3手。

```sh
idealis-check witness-step examples/model-patterns/checkout/checkout.ideal capture \
  'is(before(order.payment), Captured)' --max-states 20000
```

`place`、初回の `capture`、再送の `capture` が返る。`dead-code` は操作と引数の組の到達性を調べる。ここで指定したような前状態の枝は `witness-step` で個別に確認できる。

### 大きさの上限を変える

列の長さや `fold` の要素の数のように、検索を始める前に断る大きさがある。断る文の最後に、そのモデルを通す引数が出る。

```text
line.ideal:3:32: Syntax: size 40 outside 1..=32; --limit sequence=40 allows it
```

`--limit sequence=40,fold=40` のように渡す。何度書いてもよい。名前と今の値、上げられる最大の値は `idealis-check limits` が出す。上げても、出ていた結論は変わらない。時間とメモリを使うので、手元の予算に合わせて選ぶ。状態の数の予算は、これとは別に `--max-states` で変える。

## 宣言と式

| 書きたいもの                     | 書き方                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| -------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 名前と説明を持つドメイン用語     | `entity Worker "作業者"`。複数行は `description = """…"""`、翻訳は `description = { en: "…", ja: "…" }`。説明は名前と同じ行から書く（次の行の `description` はモデルの説明）。                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 個体の型                         | `entity Lock`。個体数は `scope Lock = 1` で指定する。旧い綴りの `sig Lock` は誤りで、`idealis-check upgrade ファイル` が `entity` に書き換える。                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| 整数の個体の型                   | `entity Month = 1..maxMonth`。個体は `maxMonth` までの整数で、`k < m`・`m + 1`・`#Month`・`max(pub)`・`sum(k: Month \| …)` に使える。両端は整数リテラル、`derive`、`fact` か `config` が `maxMonth = 3` と固定する `rel`。関係の始点と終点、操作の引数、量化と `select` の束縛に書ける。範囲の外の整数を保存すると `Declarations` の違反。範囲の外の数字をキーに書くと型エラー（`Slot = 1..3` の `4.held`、`(3 + 1).held`、`held[4] = Rice`。`4.(held - 1 -> Tea)` や `4.(held + 5 -> Tea)` のように、その番号の行がありえない関係を読むときも。端を `config` で決めるときは調べない）。                                                                                                                                                                                                                                                                                                                                        |
| 名前の付いた個体                 | `enum Carrier = Post \| Courier`。各メンバーが一つの個体になる。メンバーは1要素の集合として式に書ける（`B1.loans`、`loans.M1`、`B1 -> M1`、`B1 + B2`）。個体数は決まっているので `scope` は要らない。別の `enum` と同じメンバー名を使える（`enum Child = Running \| Done`）。`p = Done`・`Done in finished`・代入・フィールド・関係の対（`pc ++ h -> Done`）のように期待する型が決まる箇所で解決し、決まらない箇所（`some Done`）は両方の `enum` 名を出す型エラー。反例には `Parent_Done` のような内部名が出る                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 個体数の変わる型の名前付きの個体 | `entity Handler { H1, H2 }`。`H1`・`H2` は `Handler` の個体で、`enum` のメンバーと同じ箇所（式、`includes` の実引数、構成の固定、レコードのフィールド）に書ける。`scope Handler = 3` は名前付きの2個と名前のない1個。名前の数より小さい `scope` は誤り。`scope` を書かなければ名前付きの個体だけになり、名前は7個まで（`--limit entity` で変えられる）。反例や生成コードでは名前付きの個体はその名前、名前のない個体は `Handler0` のように番号で出る（使われている名前は飛ばす）。構成の固定は関係全体の値（`r = H1 -> 1 + …`）だけで、メンバーごとの固定（`H1.r = 1`）は `enum` から始まる関係に限る。型は `export model` の中に書けず、最上位で `export entity` する                                                                                                                                                                                                                                                          |
| 複数の型をまとめる               | `type Actor = Worker + Robot`。所属する個体は各型の和になる。                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 型の全体                         | 型名はその型の全要素の集合として書ける（`taken = Seat`、`taken - Seat`、`booked.c = Seat`）。全キーを同じ値にするのは `used = Client -> 0`、キー `s` の行をすべて消すのは `held - s -> Customer`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| 固定の設定・変化する状態         | `rel authorized: Lock -> set Actor`、`var holder: Lock -> lone Actor`。`rel` は運用中に変わらない設定で、検査器は `fact` と `rel` の多重度を満たすすべての設定を探す。`invariant` はどの設定でも、`reachable` はどれかの設定で成り立てばよい。多重度や `fact` で除かれた設定でしか成り立たない `reachable` は `unreachable`（探索は `complete`）。`rel allowed: Person -> some Room` の `some` だけでも、空の設定は除かれる                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 構成ごとに固定する定数           | `const limit: one Nat`。すべての `config` が `limit = 2` と固定する `rel`（TLA+ の `CONSTANT`）。固定しない構成は、その構成の位置で `config forgot: const limit is not pinned` のエラー。構成のないモデルは `fact { limit = 2 }` で固定する。固定と数えるのは `limit = 値`・`no limit`・全メンバーの `L1.owner = A1` で、値は固定済みの `const` を読んでもよい（`k = 1, limit = k + 1`）。`fact { limit > 1 }` や `or` の中の等式は数えない。多重度と形は `rel` と同じ（`set`・`lone`・`A -> one B`）。`rel` は固定しなければ自由なまま（[構成の検査](#一つのモデルを複数の構成で検査する)）                                                                                                                                                                                                                                                                                                                                    |
| 整数と真偽値の状態               | `var attempts: one Int`、`var count: one Nat`、`var online: one Bool`。`Int` と `Nat` には `scope Int = 0..3` が要る（最大 65,536 個、`--limit integers` で変えられる。rprob は、個体と合わせて 64 個を超える範囲では、整数を1つずつ持つ `var`・表・フィールド・列だけを扱い、`set Nat` は断る）。`Nat` は0以上で、範囲を外れる値（`Nat` の負の値を含む）になる更新は `scope_exit`。初期値は `init { attempts = 0, online = true }`。キーごとの整数は `var used: Client -> one Nat` で、初期値は `used = Client -> 0` または `all c: Client \| c.used = 0`（どちらも値の固定として扱い、候補を列挙しない）。`enum Run` から始まる関係は、全メンバーを `R1.seq = 1, R2.seq = 2, R3.seq = 3` と並べても値の固定になる（一部だけなら候補を列挙する）。`c.used` で読み、`used = used ++ c -> (c.used + 1)` で1増やす。`->`は`+`より強いので、括弧を省くと`(c -> c.used) + 1` になり型エラー（`set operation of different arities`） |
| 多重度                           | `set` は任意個、`lone` は0か1個、`one` は1個、`some` は1個以上。二項関係では左辺の個体ごとに右辺の個数を制約する。                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 集合と関係の演算                 | `A + B` 和、`A - B` 差、`A & B` 共通部分、`A -> B` 直積、`l.holder` join（下の「join の向き」）、`none` 空集合                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 集合についての条件               | `A in B` 包含、`A not in B` 包含しない、`A = B` 等値、`A != B` 非等値、`no A` 空、`some A` 1つ以上、`lone A` 0か1つ、`one A` ちょうど1つ、`#A` 集合の要素数、`#r` 二項関係の組数。`#A = 2`・`#A < 2` のような要素数の比較に `scope Int` は要らない                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 量化と論理                       | `all l: Lock \| 条件`、`some l: Lock \| 条件`。本体には `implies`・`iff` も置ける（`all u: User \| all g: Group \| g in u.memberOf iff u in g.members`）。1つの量化子に複数の変数を束縛できる（`all u: User, g: Group \| …`、同じ型なら `all a, b: Node \| …`）。`all u: User \| all g: Group \| …` と入れ子に書いたのと同じ意味。範囲には型のほか集合の式も書ける（`all r: reads \| r.a = r.b`、`some c: seen, d: seen - c \| …`）。値（record・variant・整数）の集合も束縛できる。`select` の束縛は1つ。`not`、`and`、`or`、`implies`、`iff`                                                                                                                                                                                                                                                                                                                                                                                  |
| `guard` のない操作               | `behavior tick() { update { used = Client -> 0 } }`。`guard` は省け、省くといつでも実行できる                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 集合から値を選ぶ引数             | `behavior step(d: -k..k)`、`behavior create(s: Open + Closed)`、`behavior take(j: queue)`。TLA+ の `E d in S : …` と同じく、引数は手の前の状態で評価した集合の要素だけをとる。引数の型は集合の要素の型（`-k..k` は `Int`、`0..k` は `Nat`、`Open + Closed` は `Status`）。型全体の引数にガードの最後の条件 `d in -k..k` を足した操作と同じ意味で、検査済みモデルと IR もこのガードを持つ。`dead-code --instances`、`pbt-cases`、explicit の TLA+ は集合の要素だけを並べる。集合の式は状態と前の引数を読める（`hop(from: at, to: from.link)`）が、後の引数と自分自身は読めない。空集合なら引数の組がなく、操作は実行されない。`scope Int` の外の整数を含みうる集合は、どの検査器も `unsupported` と答える（型全体とガードで書くと外の値を黙って落とすため）。`eventually`・`leads_to` の引数には書けない。[例](../../fixtures/set-domain/nondet-assign.ideal)                                                                    |

`P iff Q` は両方の条件の真偽が一致するときに成立する。`conflict iff some readout.Delivered and some readout.Missing` は、到着と欠落の両方が観測された場合に限って矛盾と判定する。`iff` は `implies` より弱く結合する。複数の `iff` を組み合わせるときは括弧で区切る。[配信競合](../../examples/model-patterns/subscriptions/delivery-race.ideal)

join の向き: `memberOf: User -> set Group` なら、`u.memberOf` は利用者 `u` の属するグループの集合、`memberOf.Admin` は `Admin` に属する利用者の集合。左に集合を置くと和をとる。`revoked.memberOf` は取り消された利用者のだれかが属するグループの集合で、`no revoked.memberOf` は「取り消された利用者はどのグループにも属さない」。量化子の範囲には型か集合の式を書ける（`all u: User | u in revoked implies no u.memberOf` は `all u: revoked | no u.memberOf` と同じ）。範囲の式は束縛の外で評価するので、束縛する変数自身は使えない。キー `u` の行をすべて消すには `memberOf - u -> Group`（`->` は `-` より強いので `memberOf - (u -> Group)` と同じ）か `memberOf - u -> u.memberOf` と書く。複数のキーなら `withoutKeys(memberOf, keys)`。

## 読み方の規則

### 演算子の結合の強さ

上ほど強く結合する。二項演算子は、注記のないものは左結合。

| 強さ | 演算子                                            | 例と読み方                                                                                                                                                                                                                                                                                               |
| ---- | ------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1    | `.`（join）                                       | `a.b.c` は `(a.b).c`                                                                                                                                                                                                                                                                                     |
| 2    | 前置 `#`、前置 `-`（`.` までを取る）              | `#a.b` は `#(a.b)`、`#a + 1` は `(#a) + 1`、`-a.b` は `-(a.b)`                                                                                                                                                                                                                                           |
| 3    | `->`                                              | `effects + request -> Posted` は `effects + (request -> Posted)`                                                                                                                                                                                                                                         |
| 4    | `&`、`*`、`/`、`%`                                | `a + b & c` は `a + (b & c)`、`2 * n / 3` は `(2 * n) / 3`、`-n / 2` は `(-n) / 2`                                                                                                                                                                                                                       |
| 5    | `+`、`++`、`-`（同じ強さ）                        | `a - b + c` は `(a - b) + c`                                                                                                                                                                                                                                                                             |
| 6    | `..`（範囲。並べられない）                        | `0..n + 1` は `0..(n + 1)`。範囲の和は `(0..1) + (3..4)`                                                                                                                                                                                                                                                 |
| 7    | 比較 `in`、`not in`、`=`、`!=`、`<` `<=` `>` `>=` | 1つの条件に1回だけ。`a in b in c` は誤り。同じ向きの順序の比較は並べられ、`0 <= n < 3` は `0 <= n and n < 3`。向きの混ざった連鎖と `=`・`!=`・`in` を含む連鎖は誤り。`=`・`!=` の右辺だけは比較1つを Bool 値として取る（`flag = n < 1`）。範囲の sort のキーは数字で書ける（`1.held = Tea`、`not 1.on`） |
| 8    | `no`、`some`、`one`、`lone`、`not`                | `not` は直後の条件1つ（比較を含む）にかかる                                                                                                                                                                                                                                                              |
| 9    | `and`                                             |                                                                                                                                                                                                                                                                                                          |
| 10   | `or`                                              | `p or q and r` は `p or (q and r)`                                                                                                                                                                                                                                                                       |
| 11   | `implies`（並べられない）                         | `p implies q implies r` は誤り。`p implies (q implies r)` と括弧で区切る。`p implies q and r` は `p implies (q and r)`                                                                                                                                                                                   |
| 12   | `iff`（並べられない）                             | `p iff q iff r` は誤り。括弧で区切る                                                                                                                                                                                                                                                                     |

関係への `+` は和集合で、同じキーの値を置き換えずに加える。`borrower + c -> m` は、`c` に別の借り手がいればもう1人を加え、`lone` に反する（下の「宣言に反する更新」）。既にある組 `c -> m` を足しても関係は変わらない。キーの行を置き換えるには、更新で `r[k] = e` と書く（#318）。`k` の行をすべて除いてから `k -> e` を加えるので、`e` が空ならその行は消える。意味は `withoutKeys(r, k) + k -> e` と同じ。`k` は値1つ（引数や、ガードの `one`・`some` で1つと分かる値）で、関係は2列までなので `r[a, b]` は誤り。同じ更新に `r[k] = …` と `r = …` を書くと、同じ変数への2回の代入として誤り。右が `one` か `lone` の関係（`Ticket -> lone Agent`）には、同じブロックに `r[k1] = e1, r[k2] = e2` と別々の行を書け、`withoutKeys(r, {k1, k2}) + k1 -> e1 + k2 -> e2` と同じ意味になる。キーが同じ値になり `e1` と `e2` が違えば、そのキーの行が2つになり `Declarations` の違反になる（同じ値なら1行で、違反にならない）。行は1手のどこに書いてもよい。`if` や `match` のブロックの中と外、取り込んだ操作、選択肢の `update` と最後の `update` に分けて書いた行も、同じ規則でまとまる（#416）。条件が成り立たないブロックの行は、ないのと同じ。右が `set` の関係では行が黙って合わさるので、`r[k] = …` は1手に1回だけ書ける。`r ++ s` は右辺に現れるキーの行を左辺から除いてから右辺を加え、右辺に現れないキーの行は残す。そのため `r ++ k -> e` は `e` が空のとき `k` の古い行を残す。`e` が空でありうる `r ++ k -> e` は型エラーで、`r[k] = e` を案内する。引数・名前付きの個体・sort 全体・`c.used + 1` のように空にならない値と、ガードや `if { some e }` で空でないと分かる値はそのまま書ける。[行の置き換えの例](../../fixtures/row-assignment/snapshot.ideal)数値どうしの `+` と `-` は算術になる。式の中の `#` は要素数で、宣言や仕様の参照に付ける `#`（`var #inFlight`、`claim #Name`）とは別のもの。

### 条件と代入の区切り

| ブロック                                                                                         | 区切り                                           | 意味                 |
| ------------------------------------------------------------------------------------------------ | ------------------------------------------------ | -------------------- |
| `guard`、`init`、`fact`、`invariant`、`reachable`、`transition`（`let` の後）、`if { … }` の条件 | 空白・改行・カンマのどれでもよい                 | すべての条件の `and` |
| `update`（`let`・代入・`if` ブロック）                                                           | 空白・改行・カンマのどれでもよい（`and` は誤り） | 代入を同時に反映する |
| `with { … }` の公平性の項目                                                                      | 空白・改行・カンマのどれでもよい                 | すべてを仮定する     |

カンマで区切るリスト（レコードの値、列 `Log[a, b]`、引数、`scope`）は末尾にカンマを置ける。`enum`・`variant` の選択肢は先頭と末尾に `|` を置ける（`enum Status =` の次の行から `| Draft`、`| Done` と並べる）。

条件の終わりは、式の次の字句が `+ ++ - & * -> .` のどれでもないところ。`guard { not offline request in pending }` は `not offline` と `request in pending` の2つの条件になる。量化子の本体は次のカンマまでの条件1つで、`and`・`or`・`implies` を含められる（`all k: K | k in s implies k in t`）。`all x: R | x in a, r in b` の `r in b` は量化子の外。本体に含めるには `all x: R | x in a and r in b` と書く。

次の条件が `(` か `-` で始まると、前の式の続き（呼び出しや引き算）として読まれ、誤りになる。`r in a (b + c) in a` は `a(b + c)` と読まれる。カンマを挟む（`r in a, (b + c) in a`）。読みやすさのため、1行に複数の条件や代入を書くときはカンマで区切る（`update { n = n + 1, m = 0 }`）。

`Bool` の変数は比較なしで条件に書ける（`guard { offline }` は `offline = true`）。値の `if` は `if { 条件 } then 値 else 値` で、`else` は省けない。`else if { … } then …` で続けられる。改行に意味はないので、`update` の中で値の `if` を複数行に書いてもよい。最後の `else` の値の式が終わったところ（次の字句が演算子でないところ）で代入が終わり、次の名前から次の代入になる。

```text
update {
  at = if { at = S0 } then S1
    else if { at = S1 } then S2
    else S3
  moves = moves + at
}
```

enum のメンバーや `variant` のタグごとに分けるときは `match` を使う（#396）。すべてのメンバーを1回ずつ書かないと誤りになるので、後からメンバーを増やしたときに、直す場所がエラーで分かる。[例](../../fixtures/match/orders.ideal)

```text
derive price(p: Plan) = match p {
  Basic => 3
  Plus | Trial => 2
  Staff => 0
}
behavior step(to: Desk) {
  update {
    match order {
      Open => { order = Paid(price(plan)) }
      Paid(amount) => { gold = gold + amount, order = Sent(to) }
      Sent(_) => {}
    }
  }
}
```

- 対象は1つの値。`lone` の値は、`if { some e } then match e { … } else …` のように先に確かめる。
- 値の腕には条件も書ける（`Basic => gold > 0`）。`match` は条件の位置にも置ける。更新の腕は `{ 代入 }` で、代入しない変数は値を保つ。
- `Paid(amount) =>` の `amount` は、その腕の中だけでタグの値を指す。使わないときは `Paid =>` か `Paid(_) =>` と書く。`Open | Sent =>` のように並べたタグの値には名前を付けられない。
- 残り全部を受ける `else` や `_` はない。同じ扱いにするメンバーを `|` で並べる。
- 腕に `expect unreachable "理由"` を置け、`branches` は腕ごとの条件を分岐として報告する。

#### 条件を Bool 値として書く

Bool 値を書く位置には条件をそのまま書ける。`bool { 条件 }` と同じ意味で、検査済みモデルと IR も同じになる。

| 位置                                                                         | 例                                                                                                                                                          |
| ---------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `update` の右辺と `let`                                                      | `flag = flag or n > 1`、`online = not online`、`let late = n >= 3`                                                                                          |
| `derive` の本体                                                              | `derive terminated = stage in Finished + Stopped`                                                                                                           |
| 値の `if` の腕                                                               | `x = if { c } then a or b else not a`。`else` の腕の後に `or d` などを続けると構文エラー。`(if … else a) or d` か `if … else (a or d)` と括弧で書く         |
| レコードのフィールド、集合の要素、variant と `derive` と `includes` の実引数 | `Mark { ok: n < 1 }`、`{n < 1, flag}`、`Flag(n < 1)`、`limitHit(n > 0)`                                                                                     |
| 括弧の中                                                                     | `(n < 1) = flag`、`flag = (stage = Run)`                                                                                                                    |
| 条件の `=`・`!=` の右辺（`init`・`guard`・性質・構成の固定）                 | `init { flag = n < 1 }`。右辺は比較1つか `not`・`no`・`some` などの条件1つ。Bool 値どうしの `=`・`!=` を括弧なしで `and`・`or` の隣に書くと誤り（下の段落） |

値の位置の条件では、括弧の外に `=` を書けない（`flag = stage = Run` も `flag = a and y = b` も誤り）。代入の `=` と区別できないので、`flag = (stage = Run)` か `flag = bool { stage = Run }` と書く。`!=`・`<`・`in` などは括弧なしで書ける。量化子の本体の `=` も括弧の外なら誤りで、`flag = (all k: K | k.v = 1)` と書く。

条件の中では、両辺が Bool 値の `=`・`!=` を括弧なしで `and`・`or`・`implies` の隣に置くと型エラーになる（`flag = a or b`、`a or b = flag`、`flag = a implies b`）。`update` の `flag = a or b` は `a or b` の代入だが、条件では `and`・`or`・`implies` が `=` より弱いので `(flag = a) or b` と読め、同じ字面が場所で意味を変えるため。`(flag = a) or b` か `flag = (a or b)` と括弧で書く。Bool でない値の比較（`stage = Run or stage = Done`）と、`iff` の隣の比較（`flag = other iff flag`。Bool の `=` は `iff` と同じで、どちらに区切っても真偽が同じ）、これらの隣でない比較（`flag = other, other`）はそのまま書ける。

`transition 名前 on 操作 { … }` の本体では、操作の引数を同じ名前で読む。`before` も `after` も付けない状態の名前は操作前の値で、`s` は `before(s)` と同じ。操作がほかの操作に取り込まれている（`includes`）なら、取り込む手のすべてで判定する。部品の `transition Grows on inc` は、根の `behavior tick() includes c.inc()` の手で検査される。操作に結果があれば、それも名前で読める（#400）。操作の `guard` が成り立つ手だけを判定するので、`guard { some held }` の操作では `held` を値1つとして読める。本体が操作の引数を読むなら（引数から決まる結果を読むときも）、取り込む手は同じ名前の自分の引数をそのまま渡す（`tick(k: Nat) includes c.add(k)`）。[部品の性質の例](../../fixtures/includes/transition/component.ideal)

### 宣言に反する更新

`lone`・`one`・`some` に反する状態を作る更新があると、その状態には `invariant` も `reachable` も評価せず、その先も探索しない。その1歩には `transition` の性質も評価しない。違反は組み込みの問い `Declarations` が `violated` として報告する。宣言と同じ内容の `invariant`（`var loans: Book -> lone Member` に対する `all b: Book | lone b.loans`）は、宣言が守られていれば `holds`、宣言に反する更新があれば下のとおり `unknown` になり、`violated` にはならない。規則に名前を付けて残したいときに書く。

探索が完全でなくなるので、範囲外（`scope_exit`）と同じく、ほかの問いの `holds` と `unreachable` は `unknown` になる。4つの検査器すべてで同じで、`diagnostics` に `declaration_violation` が付く（SAT には `depth` がない）。`violated` と `reachable` は違反より前の正しい状態で見つかった証拠なので、そのまま返す（参照評価器と rprob ではこれにも同じ診断が付く）。`leads_to` や `eventually` などの時相の問いも `unknown` になる。

`--expect holds` は `unknown` では通らない（終了コード 3）。`idealis-check witness model.ideal Declarations` で違反までの操作列を取り出し、`guard` を足すか宣言を直す。

| 起きたこと                                       | 判定への影響                                                                                  |
| ------------------------------------------------ | --------------------------------------------------------------------------------------------- |
| 更新が多重度に反する                             | その後は探索しない。`holds`・`unreachable` は `unknown`（`declaration_violation`）            |
| 整数が `scope Int` を外れる、列が `max` を超える | その後は探索しない。探索が完全でなくなり、`holds`・`unreachable` は `unknown`（`scope_exit`） |
| `init` が多重度や整数の範囲に反する              | その初期状態を除く。初期状態が1つもなければ、すべての問いが `empty`                           |

### 判定の語

| 判定          | 意味                                                                                               |
| ------------- | -------------------------------------------------------------------------------------------------- |
| `holds`       | 調べた範囲で、性質に反する状態・遷移・実行がない                                                   |
| `violated`    | 反例がある。`depth` は反例までの操作の数                                                           |
| `reachable`   | 条件を満たす状態がある。`depth` はそこまでの操作の数                                               |
| `unreachable` | 調べた範囲で、条件を満たす状態がない                                                               |
| `empty`       | 初期状態が1つもない。合格ではない                                                                  |
| `unknown`     | 探索が終わっていない。理由は `diagnostics`（`budget`、`scope_exit`、`declaration_violation` など） |
| `error`       | 検査器が失敗した                                                                                   |

性質の名前の後に `expect` で期待する判定を書ける（`invariant NoDoubleCharge expect violated { … }`、`reachable Refunded expect unreachable { … }`、`transition X expect violated on act { … }`、`leads_to Y(x: T) expect violated with { … } { … } { … }`）。書かなければ、`reachable` は `reachable`、ほかの性質と `Declarations` は `holds` を期待する。`idealis-check model.ideal` は、期待に反する確定した判定（`coverage` が `complete` の `holds`・`unreachable`・`empty`、または `violated`・`reachable`）が1つでもあれば終了コード1で終わり、標準エラーに性質と検査器を書く。`unknown` と `bounded` の結果は失敗にしない。`--question X --expect V` を指定したときはその期待が優先する。仕様の `claim` の期待とモデルの期待（既定を含む）が違えば、`spec-check` は D4 として報告する。

`holds` と `unreachable` がどこまでを調べた結果かは `coverage` で読む。`complete` は到達できる状態をすべて、`bounded` は初期状態から `steps` 回までの遷移の経路を調べた結果（SAT の経路長、または下の深さの上限）。`bounded` の `holds` は証明ではない。

### 一つのモデルを複数の構成で検査する

TLA+ の一つのモジュールに複数の `.cfg` を用意するように、`config` で検査の構成を並べる。性質は一度だけ書き、すべての構成で検査する。

```text
const atomic: one Bool
const cap: one Nat
invariant NoOverDelivery { served <= cap }

config naive  { atomic = false, cap = 1, scope Handler = 2, Int = 0..3 } expect { NoOverDelivery violated }
config atomic { atomic = true,  cap = 1, scope Handler = 2, Int = 0..3 }
```

| 書くもの                             | 意味                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| ------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `rel = 値`                           | `rel` か `const` の値を固定する（`fact` と同じ意味）。値は閉じた式（リテラル、メンバー、sort と演算子。`if`・`select`・`sum`・`rel` の名前は誤り）。候補を列挙せずに束縛する。`var` や `rel` でない名前は誤り                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `R1.seq = 1, R2.seq = 2, R3.seq = 3` | 列挙型から始まる二項の `rel` をメンバーごとに固定する。`seq = R1 -> 1 + R2 -> 2 + R3 -> 3` と同じ。すべてのメンバーを書く。二つの enum が共有するメンバー名は、`rel` が始まる enum のものになる                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `scope …`                            | 固定の後に書く。モデルの `scope` を丸ごと置き換える（個体数、`Int`、`steps`）。書かない構成はモデルの `scope` を使う。構成があるとモデルの `scope` 行は省ける。必要な個体数がなければ誤り                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `expect { 性質 判定, … }`            | その構成だけ性質の期待を上書きする。ほかの構成は性質自身の `expect`（なければ既定）。構成のモデルでは部品の性質も `east.Inv` で書ける                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| `checks { 性質, … }`                 | その構成で検査する性質を選ぶ（#283）。書かない構成はすべての性質を検査する。選ばない性質は検査せず、各検査器の答えが `skipped`（`detail` は `not selected by config 名前`、`coverage` は `{"kind": "none"}`）になる。`invariant`・`reachable`・`always reachable`・`transition`・`deadlock`・時相の性質を書け、部品の性質は `east.Inv`。固定の前にも `scope` の後にも書け、ほかの項目とはコンマで区切る（`scope Int = 0..3, checks { A }`）。`deadlock` の性質も選べる（`deadlock` コマンドの `--unless` の問いは影響を受けない）。答えられない検査器は選ばない構成でも `unsupported` のまま。存在しない名前、同じ名前の重複、空の `checks {}`、`Declarations`（常に検査する）、選ばない性質への構成の `expect` は誤り |

`const` はすべての構成が固定する。固定を書き忘れた構成は、モデルを読むときにその構成の位置のエラーになり、`--config` でほかの構成を選んでも検査を始めない（TLC が CONSTANT に値のない cfg を拒否するのと同じ）。`rel` で書いて固定を忘れると、検査器はその `rel` のすべての値を探し、`reachable` は意図しない値で成り立ちうる。[固定漏れの例](../../fixtures/constants/unpinned.ideal)

`idealis-check model.ideal` はすべての構成を検査し、JSON の各問いに `config` を付ける。期待に反する構成が1つでもあれば終了コード1で、標準エラーに `構成: 性質: expected …` を書く。`--config 名前` で1つを選ぶ。`capabilities`・`witness`・`witness-step`・`dead-code`・`generate`・`validate`・`observation-pair` は構成のあるモデルに `--config` が必要で、`generate ir --config 名前` は固定と範囲を反映した構成なしのモデルを出す（IR には構成を載せず、構成の期待は `expectations` に、`checks` は `selection` に載せる）。`validate` は期待が `holds` の不変条件と遷移の性質だけで観測した状態を制約する。`violated` を期待する性質（罠の性質）を破る状態や手順は、モデルの内側として受け付ける。`generate … rust --config 名前` の `conformance()` は選んだ構成を検査し、entity の個体が同じ構成は `CONFIGS` に並び `conformance_in(構成, budget)` で検査できる。すべての構成の型が同じモデルは `--config` なしでも `generate … rust` でき、そのときは `conformance_in` だけを出す。`generate` の `--public`・`branch-map`・`source-view`・`dictionary` は `--config` を取らず、構成のあるモデルも受け付けない。`deadlock` も `--config` を受け付ける。ほかのコマンド（`coverage`、`branches`、`explain`、`contracts`、`spec-check` など）は構成のあるモデルを受け付けない。構成を書かないモデルの JSON と終了コードは変わらない。

`skipped` は判定ではない。合格にも失敗にも確定した判定にも数えず、性質の `expect` は選ばない構成では使わない（`validate` の制約にもしない）。`--question X` で X を選ばない構成は `skipped` を返し、ほかの構成の答えで終了コードが決まる。すべての答えが `skipped` なら何も検査していないので、標準エラーに `構成: 性質: not checked: not selected by config 名前` と `nothing was checked` を書いて終了コード3で終わる（`--expect` を付けても同じ）。`generate ir --config 名前` は選んだ性質を `selection`（`config` と `checks`）に載せ、IR からも同じ答えを返す。`capabilities` は選ばない問いの各検査器を `"status": "skipped"` にし、`witness` は `"verdict": "skipped"` を返す。`checker-request` は選ばない問いを拒否する。`--question` のない実行で、選んだ検査器のどれも答えられない選ばない問いは、`answers` が空で `unsupported` に検査器と理由を載せた報告になり、標準エラーに `構成: 性質: not checked: not selected by config 名前` を書いて、終了コードを決めない（`--question` で明示すると `no checker answers` の誤りで終了コード2）。[性質を選ぶ構成の例](../../fixtures/configs/selected-checks.ideal) · [3つの構成の例](../../fixtures/configs/frequency-cap.ideal) · [構成のモデルの例](../../fixtures/configs/composition/system.ideal)

一つの構成でだけ検査する性質には `unchecked` を付ける（#304）。`checks` だけで書くと、その性質を検査しないすべての構成にほかの性質を並べることになり、性質を足すたびにすべての一覧を直す。

```text
invariant Small { x <= 2 }
invariant Typed { x in 0..2 }
unchecked invariant Note { x = 0 }
config a    { mode = true,  scope Int = 0..2 }
config b    { mode = false, scope Int = 0..2 }
config note { mode = true,  scope Int = 0..2, checks { Note } } expect { Note violated }
```

`unchecked` の性質は、`checks { … }` がその性質を挙げる構成だけが検査する。構成のない実行、`checks` のない構成（上の `a`・`b`）、挙げない `checks` の構成では `skipped`（`detail` は `unchecked, and no config's checks names it`、`checks` のある構成では `not selected by config 名前`）になり、性質の `expect` を使わない。`invariant`・`reachable`・`always reachable`・`transition`・`eventually`・`leads_to`・`deadlock` のどれにも付けられ、部品の中の性質は `checks { east.Note }` で選ぶ。印のない性質はこれまでどおり検査する。性質でない宣言に付けると印の位置で誤りになり、`checks` のない構成の `expect` が `unchecked` の性質を挙げても誤り。`--question Note` を選ぶ構成なしで実行すると、選ばない構成の問いと同じく `skipped` を返し、すべてが `skipped` なら終了コード3。IR は印を `unchecked`（性質名の一覧）に載せ、印のない古い IR はすべての性質を検査する。`rule` の中の性質にも付けられる。`coverage`・`branches`・`dead-code`・`deadlock`・`explain` は検査しない性質（選ばない構成の性質も）を評価せず、その性質を消したモデルと同じ結果を返す。列挙の `|` の後の `unchecked` は、同じ行に性質の宣言が続けば印、行がそこで終わればメンバー（`enum E = A | B |` の次の行の `unchecked invariant X` は印、`enum E = A | unchecked` の次の行の `invariant X` は印のない性質）。[`unchecked` の例](../../fixtures/configs/unchecked.ideal)

### 一つのファイルに複数のモデルを書く

モデルは `model 名前 { … }` と書き、宣言を波括弧の中に置く。波括弧のない `model 名前` は誤り（`write the model's declarations inside braces`）で、それより前の書き方で書いた記録は `idealis-check upgrade ファイル` で波括弧の付いた形にしてから読む。閉じ括弧の後には何も書けない。最初の `model` より前には型（`enum`・`type`・`sequence`・`variant`・`record`・`data`・`sig`・`entity`）だけを書け、すべてのモデルが共有する。`var`・`rel`・操作・性質・`config` などはそのモデルのもので、ほかのモデルからは見えない。`import` もそれを書いたモデルだけが読み、最初の `model` より前の `import` は共有する。`instance`・`connect` はモデルの中に書く。

字下げは括弧1段につき2文字で、`idealis-check fmt ファイル…` が揃える（`--check` はずれたファイルを表示して 1 で終わる）。式を次の行に続けるときは文の最初の行より深く下げれば、その下げ幅は保たれる。

```text
enum Light = Red | Green

model Switch {
  var lamp: one Light
  ...
}

model Steady {
  rel start: one Light
  ...
  config red { start = Red }
}
```

`idealis-check file.ideal` はすべてのモデル（構成があれば各構成）を検査し、JSON の各問いに `model` を付ける。期待に反すれば終了コード1で、標準エラーに `モデル: 構成: 性質: expected …` を書く。`--model 名前` で1つを選ぶ。モデルが複数あるファイルでは、`--config` と `--question` に `--model` が必要で、モデルを読むほかのコマンド（`capabilities`・`witness`・`coverage`・`generate` など）も `--model` を求める。`text-lint`・仕様のコマンド・`component`・`checker-verify`・`record-itf` は `--model` を取らない。モデルが一つのファイルの JSON は変わらず、`--model` はそのモデルの名前だけを受け付ける。`--model` はコマンドに渡したファイルからだけ選ぶので、モデルが複数あるファイルは名前を挙げない `import "path"` で取り込めず、`.project.ideal` の断片にもできない。`import { 名前 } from` なら、根のモデルがいくつあっても、最初の根の `model` より前の型と部品だけを読む。[2つのモデルの例](../../fixtures/models/two-lights.ideal) · [合成と並べる例](../../fixtures/models/composed.ideal)

### `scope steps` が効く検査器

`steps` は初期状態からの遷移の数で、どの検査器でも同じ。`steps = 2` なら初期状態と、1回目・2回目の操作の後まで（深さ2までの違反を含む）。SAT（`--checker sat`）は常にこの経路長で探し（Alloy には状態の数 `steps + 1` を渡す）、既定は4、上限は31。`--sat-steps N` はこの実行の `steps` を上書きし、下の深さの上限にも効く。

SAT の `violated`・`reachable` は、反例の中で性質が初めて破れる（満たされる）状態までの操作の数を `depth` に、そこまでの操作列を `answers[].trace`（`witness` と同じ `config`・`initial`・`commands`・`finalState`）に付ける。SAT の反例は最短とは限らないので、`depth` は参照評価器の最短の深さより大きいことがある。操作を読み戻せない手があれば、`trace.undecoded` にその理由が入る。

参照評価器・explicit・rprob は、まず到達できる状態をすべて探す。その答えが `complete` に決まれば、`steps` は答えを変えない。`steps` を超える深さの反例も `violated`（`complete`）のまま返す。すべてを探しきれずに `unknown` になるとき（`scope_exit`、`declaration_violation`、予算切れ）だけ、`steps` を深さの上限として答え直す。

| `steps` 回までの遷移で起きたこと                                   | 答え                                          |
| ------------------------------------------------------------------ | --------------------------------------------- |
| 違反も到達もなく、どの状態も整数の範囲と宣言を守る                 | `holds`・`unreachable`（`bounded`、`steps`）  |
| 違反・到達がある                                                   | `violated`・`reachable`（`bounded`、`depth`） |
| 状態が整数の範囲を外れる、更新が宣言に反する、予算内に調べきれない | `unknown` のまま（元の `diagnostics`）        |

```text
model counter {
  var n: one Nat
  init { n = 0 }
  behavior inc() { update { n = n + 1 } }
  invariant NonNeg { n >= 0 }
  scope Int = 0..2, steps = 2
}
```

`n` が範囲を外れるのは3回目の遷移の後（`n = 3`）なので、`NonNeg` は3つの検査器で `holds`（`bounded`、`steps: 2`）。`steps = 3` なら範囲外の状態が上限の内側に入り、`unknown`（`scope_exit`）。対象は `invariant`・`reachable`・`transition`・`Declarations`。`eventually`・`leads_to` などの時相の問いは実行全体を見るので、上限の内側だけでは答えない。これまでどおり `complete` の答えか、`unknown` になる。`bounded` の `holds`・`unreachable` は確定した判定ではないので、`expect` に反しても終了コード1にはならず、確定した判定が1つもなければ終了コード3。`steps` を書かないモデルの答えは変わらない。

`steps` は `scope Client = 1, steps = 4` のように個体数と同じ `scope` 文に書ける。`enum` だけのモデルでは `scope steps = 6` を単独の行に書ける。整数の範囲と同じ行にも書ける（`scope Int = 0..2, steps = 8`）。`steps` が特別な語なのは `scope` の中だけで、`var steps: one Nat` のように変数・フィールド・引数の名前に使える。`scope steps = n` と区別できないので、entity の名前にはできない。同様に `action` も宣言の先頭以外では名前に使える（`data Event = { action: Kind }`）。

### 公平性

| 書き方                              | 意味                                                                                                  |
| ----------------------------------- | ----------------------------------------------------------------------------------------------------- |
| なし（`fairness` も `with` もない） | どの操作もいつまでも起きずに止まり続ける実行を許す。`leads_to` や `eventually` はこの実行で反例になる |
| `fairness weak a`（モデル）         | 各性質の既定の公平性                                                                                  |
| `with { … }`（性質）                | モデルの `fairness` を置き換える。足すのではない。`with {}` は公平性なし                              |
| `weak a`                            | `a` の引数のどれかが有効であり続けるなら、どれかの引数の組で `a` がいずれ起きる                       |
| `weak a(*)`                         | 有効であり続ける引数の組のそれぞれで、`a` がいずれ起きる。引数のない操作では `weak a` と同じ          |
| `strong a`、`strong a(*)`           | 有効になる機会が繰り返しあれば（ずっと有効でなくても）、いずれ起きる。引数の組の扱いは `weak` と同じ  |
| `weak (a \| b)`、`strong (a \| b)`  | `a` か `b` のどれかが有効であり続ける（`strong` なら繰り返し有効になる）なら、どれかが起きる          |

`with` に挙げていない操作には仮定がない。止まり続けても、ほかの操作だけが繰り返し起きる実行も反例になり得る。有効な操作がなくなって止まった実行は、どの公平性も満たす（有効であり続ける操作がない）。止まった状態が後件を満たさなければ `leads_to`・`eventually` の反例になる。状態を変えない1歩（何も変えない操作の実行を含む）は、その操作が起きたとも有効だったとも数えない。たとえば全員の回数を0に戻す `guard` のない `tick` は、全員が0の状態では有効と数えない。`leads_to { A.used = 2 } { A.used < 2 }` では、前件が成り立つ間は `tick` が状態を変えるので有効であり続け、`with { weak tick }` で `holds`、`with {}` で `violated` になる。

有効になったり無効になったりを繰り返す操作では、`weak` と `strong` の結果が分かれる。

```text
behavior toggle() { update { open = not open } }
behavior serve() { guard { open, waiting } update { waiting = false } }

leads_to Served with { weak toggle weak serve } { waiting } { not waiting }
```

引数のない性質は `leads_to Served with { … } { 前件 } { 後件 }` と書く。`with` を省くとモデルの `fairness` を使い、それもなければ `with {}` と同じ。

公平性の選び方: (1) 後件に必要な操作を挙げる。(2) その操作を有効にする条件を、ほかの操作が無効にできるなら `strong`、できないなら `weak`。(3) 引数ごとに起きてほしいなら `a(*)`。`a` だけだと、ほかの引数の組で起き続ければ足りる。`strong a(*)` は `strong a` を含む（引数の組は有限なので、繰り返し有効になる組が必ずある）。`weak a(*)` は `weak a` を含まない。有効な引数の組が入れ替わり続けると、どの組もずっとは有効でないので `weak a(*)` は効かず、`weak a` は効く。同じ操作を `with` に2回挙げると型エラー（`duplicate fairness`）になる。どちらでも結果が同じなら、要件に近いほう（引数ごとの進行なら `a(*)`）を書く。(4) 有効にする条件を作る操作（下の `toggle`）にも公平性を付ける。

`weak (a | b)` は TLA+ の `WF_vars(A \/ B)` で、`weak a weak b` とは別の仮定になる。`a` と `b` が交互にしか有効にならず、どちらかは常に有効な場合、`weak a weak b` は両方とも起きない実行を許し、`weak (a | b)` は許さない。逆に `strong (a | b)` は `b` だけが起き続ければ満たされ、`a` が飢えても反例にならない。メンバーが1つの `weak (a)` は `weak a` と同じ。グループの中に `(*)` は書けない。同じ操作の集合を2回挙げると（順序と `weak`・`strong` によらず）型エラー（`duplicate fairness`）。`weak a weak (a | b)` は両方の仮定として受け付ける。

`toggle` が起き続けると、`serve` は `open` のときだけ有効で、ずっと有効ではない。`weak serve` はずっと有効な操作にしか効かないので、`toggle` だけが起き続ける実行が反例になり、`violated`。`strong serve` にすると、有効になる機会が繰り返しあるので `serve` がいずれ起き、`holds`。`weak toggle` を外すと、`toggle` が起きずに `open = false` で止まり続ける実行があり、`strong serve` でも `violated`。

`type Registration = LegacyRegistration + CurrentRegistration` とすると、停止・制御の引数に `Registration`、旧形式の送受信に `LegacyRegistration` を使える。全登録と旧登録を `&` で交差させた結果は旧登録の集合になる。[デコーダーの更新](../../examples/model-patterns/crash-recovery/decoder-membership.ideal)

`keys(relation)` は、二項関係に現れる左側の値を重複なく返す。`pending: Ticket -> lone Connection` なら、`keys(pending) in issued` で接続中のチケットが発行済みであることを検査できる。型の付いた空の関係からは空集合を返す。[接続の再利用](../../examples/model-patterns/subscriptions/delivery-slot-reuse.ideal)

`select(ticket: Ticket | ticket.issued < floor)` は、有限の `Ticket` から条件を満たすキーの集合を返す。更新の右辺で使うと、条件も更新前の状態で評価される。期限切れのキーを `expired` に束縛し、`withoutKeys(receipts, expired)` で二項関係からそのキーを持つ行をすべて除く。[一括削除のモデル](../../examples/model-patterns/offline-merge/batch-retention.ideal)

`sum(m: paid | m.amount)` は、集合 `paid` の各月について `m.amount` を足した整数を返す。`sum(m: Month | m.amount)` のように sort 全体も書ける。本体は束縛ごとに整数1つでなければ型エラー。同じ値を持つ月も束縛ごとに数え、`paid` が空なら0。ガード・更新・性質・`derive` のどこでも整数として使える（`total = total + sum(m: pending | m.amount)`）。範囲の検査は、sort の個体数と本体の値域から和の上下界を見積もる。SAT（Alloy）は対応外と答える。値の集合も足せる（`sum(r: reads | r.a)`）。[月ごとの支払いの例](../idealis-check/tests/sum.rs)

`map(w: Worker | w.assigned - t)` は、各 `w` について `w -> v`（`v` は `w.assigned - t` の各値）の行を集めた二項関係を返す。`assigned = map(w: Worker | w.assigned - t)` は全員の割り当てから `t` を外す。本体が空のキーには行がなく、定義域の外のキーにも行がない。`map(w: W1 | w.assigned)` は `W1 -> W1.assigned` と同じ。本体は値の集合でなければ型エラー。`map(w: Worker | #w.assigned)` のように整数も値にできる。rprob が扱うのは、sort 全体の `map` の保存と、`w.map(…)` のようにキー1つで読む場合。SAT（Alloy）は対応外と答える。[割り当ての例](../idealis-check/tests/map.rs)

`fold(item: offers, left = gold | pay(left, item))` は、列 `offers` を先頭から順に見て、`left` を本体の値で置き換えていき、最後の値を返す。`left` は `gold` から始まり、列が空なら `gold` のまま。1回の操作で複数の要素を順番に処理し、前の要素の結果を次の要素が読むときに使う。

- 順に見られるのは、列、範囲 `lo..hi`、範囲の sort（`entity Slot = 1..8`）。集合と enum（`ordered enum` も）は型エラー。順序によらない合計は `sum(x: S | e)` で書く。
- 累積値は値1つ（整数、個体、`Bool`、レコード、列）、関係、集合のどれか。種類の違う値を一緒に運ぶときはレコードにする: `fold(item: offers, p = Purse { gold: gold, bought: 0 } | if { p.gold >= item.price } then Purse { gold: p.gold - item.price, bought: p.bought + 1 } else p)`。
- 関係から始めると、関係を持ち回る: `hp = fold(u: order, h = hp | if { u.h > 0 } then h ++ u.target -> max({0, u.target.h - 1}) else h)`。行動順に1人ずつ攻撃し、前の人の攻撃で倒れた人は攻撃しない。`u.h` は、そこまでの攻撃を反映した `u.hp`。
- 関係のキーごとの値の数は、始まりの関係と同じ（`hp` が `Unit -> one Nat` なら `one`）。本体が行を除くなら、型を書いてゆるめる: `fold(u: order, h: Unit -> lone Int = hp | withoutKeys(h, u))`。
- 集合は、型を書いたときだけ持ち回る: `fold(i: 1..steps, s: set Pos = {at} | s + s.next)` は `steps` 歩で届くマス。整数の集合を合わせるときは `union(s, t)`。
- 型の書き方は `derive` の引数と同じで、値1つにも書ける（`n: Int = 0`）。
- 整数の累積値の型は `Int`。関係と集合の整数も、型を書かなければ `Int`。`derive pay(left: Int, …)` のように受ける側を `Int` で宣言する。
- 途中の値は `scope Int` の外に出てもよい。保存する最後の値だけを判定する。
- 要素は最大32個（`--limit fold` で変えられる）。SAT（Alloy）は対応外と答える。`inductive` は値1つの累積値だけを扱う。rprob は `h ++ u.target -> …` のように計算したキーの行を足す本体に、対応外と答える。本体が累積値を1段で何度も読む長い範囲では、rprob も対応外と答える。

[店の例](../../fixtures/fold/shop.ideal)と[戦闘の例](../../fixtures/fold/battle.ideal)

`{1, 2}`、`{Red, Green}`、`{Imp(1), Plain()}` は集合のリテラル。要素は1つの値か atom で、同じ sort にそろえる（集合を並べると型エラー。集合を合わせるときは `+`）。`union(1, 2)` と同じ意味で、`{}` は `none`。`config` の固定（`values = {1, 2}`）、`fact`、ガード、更新、性質のどこにも書ける。条件の先頭に書くと `{` が条件のまとまりと読まれるので、`{1, 2} = values` のように直後に比較か集合演算を置く（`-` で始まる式は `values = …` の向きに書く）。`all r: reads | r.a = r.b` のように集合の式で量化すれば、値の集合の各要素について調べられる。`all r: Snapshot | …` のように値の sort を直接束縛すると型エラー。[集合のリテラルの例](../idealis-check/tests/set_literals.rs)

`lo..hi` は `lo` から `hi` までの整数の集合で、`lo > hi` なら空になる。両端は整数1つの式で、`-k..k` や `0..len(log) - 1` と書ける。`x in 0..cap`、`#(1..n)`、`0..2 = {0, 1, 2}` のように整数の集合を書く場所で使え、`all d: -k..k | …`・`select(n: 1..3 | …)`・`sum(n: 1..3 | …)` の束縛にも書ける。`sum` の束縛は集合の式なので `sum(n: Nat | …)` は書けず、範囲を明示する。`..` は `+` や `-` より弱く結合するので、`0..n + 1` は `0..(n + 1)`。範囲を含む `+` と `-` は和集合と差集合になり、`(0..1) + (3..4)` は `{0, 1, 3, 4}`。範囲は `scope Int` の外に出てもよく、参照評価器と explicit は外の整数も束縛し、状態に書けば `scope_exit` になる。rprob は `x in 0..k + k` や `d in -k..k` のように範囲を `in`・`not in` の右辺に書き、左辺が整数1つか状態の集合か別の範囲なら、両端との比較として扱う。左辺が `union(x + 1, s)` のような計算した集合なら範囲を作るので、次の制限を受ける。集合として使う範囲（`#`、`=`、和集合、状態への代入）と束縛に書く範囲は、構成で固定した値で両端を見積もっても `scope Int` の外に出うるなら `unsupported` と答える。1つの範囲の要素は 65,536 個まで。`-k`・`-(a + b)` は整数1つの符号を反転し、`0 - k` と同じ意味になる。[範囲の例](../idealis-check/tests/int_ranges.rs)

`entity Month = 1..maxMonth` は、`1` から `maxMonth` までの整数を個体とする型。`rel maxMonth: one Nat` を `config two { maxMonth = 2 }`・`config three { maxMonth = 3 }` で固定すると、構成ごとに月の数が変わる。`var pm: Month -> lone Month`、`var pub: set Month`、`select(k: Month | k < now and k in pub and no k.pm)` のように、`enum` と `rel index` を使わずに整数として比較できる。`now = now + 1` のように整数を保存でき、範囲の外なら `Declarations` が `violated` になる。和集合は `union(pub, m)`（範囲の型どうしの `+` は算術）。`data Cell = { x: Axis, y: Axis }` のようにレコードのフィールドにも書け、範囲の外の整数を持つ値の保存も `Declarations` の違反になる。列の要素と variant のペイロードには直接書けないので、範囲のフィールドを持つ `data` を使う。rprob は範囲が `scope Int` に収まるときだけ答え、SAT は整数を扱わない。Rust・TypeScript・Go・MoonBit のバインディングは生成できない（`schema` と `ir` は生成できる）。[範囲の型の例](../idealis-check/tests/range_sorts.rs)

`a / b` は商、`a % b` は余り。`copies / 3` は3枚ごとの組の数、`copies % 3` は残りの枚数、`round % 2 = 0` は偶数の判定。負の数は切り下げで、`-7 / 3` は `-3`、`-7 % 3` は `2`（TLA+ の `\div` と `%` と同じ）。Rust・Go・TypeScript・MoonBit の割り算は0に向かって丸めるので、負になりうる値を割る実装と比べるときは注意する（Rust なら `div_euclid`）。除数は正の整数リテラルか `const` だけで、`var`・`rel`・式は型エラー。`const` の値が0以下の構成もエラーになる。SAT は対応外と答える。[例](../../fixtures/division/growth.ideal)

`age: Person -> one Nat` の値が1つに決まるのは、キーが `Person` のときだけ。もっと広い型のキー（`p: Party`、`Slot = 1..3` に対する `n: Nat` や `s + 1`）で読んだ `p.age` は空かもしれないので、計算や比較に使うと型エラーになる。`some p.age`・`p in Person`・`n in 1..3` をガードか `if` か `implies` の左に置くか、引数や束縛変数を `q: 1..3` と宣言する。`s < 3` のような大小比較からは推論しないので、`s + 1 in Slot` と書く（#390）。`s: keys(spare - 1 -> Tea)` のように、整数の組を引いたり、範囲の中の数字の組を足したりした関係のキーは、`Slot` の値として読める（#435）。`last - 1` のように、数字と `derive` と、`fact` で固定した `rel` だけの計算は、求めた数字と同じに扱う（#439）。範囲の sort どうしは、両端が `config` を選ぶ前に決まるなら数字で比べる。`Slot = 1..3` は `Wide = 1..5` に収まるので、`s: Slot` で `tally: Wide -> one Nat` を引いた `s.tally` は整数1つとして使える（#437）。

`max(s)` と `min(s)` は整数の集合 `s` の最大値と最小値を返し、`s` が空なら空集合を返す。算術や `one` の変数への代入で整数1つとして使うには、`s` が空でないことを型検査器が分かる位置に書く。`if { no s } then 0 else max(s)`、`if { some s } then max(s) + 1 else 0`、ガードに `some s` を置いた更新の `top = max(s)` がそれに当たる。和集合はどちらかの辺が整数1つか空でないと分かれば空でないので、`min({a, b})` や `max(union(s, n))` はそのまま使える。ガードのない `max(s) + 1` は `Check presence with some` の型エラー。[範囲の例](../idealis-check/tests/int_ranges.rs)

`ordered enum Rank = Bronze | Silver | Gold` と宣言すると、メンバーを宣言した順（左が小さい）で比べられる。`r > rank`、`Bronze < r <= Gold`、`max(Unit.rank)`、`min(select(r: Rank | r > rank))`（次の階級）のように書く。比べる両辺は同じ enum の値1つで、`max`・`min` は整数の集合と同じく、空の集合には空集合を返す。`ordered` のない enum を比べると、宣言の直し方を示す型エラー。順序に数は付かないので `rank + 1` や整数との比較は書けない。[昇格の例](../../fixtures/ordered-enum/promotion.ideal)

`choose(b: best)` は集合 `best` の要素を1つ返し、`choose(b: Bidder | b.bids > 0)` は条件を満たす要素を1つ返す。TLA+ の `CHOOSE` にあたり、同じ集合からは常に同じ要素を選ぶ。どの検査器も entity の宣言順（名前付きの個体が先）、enum のメンバーの順（`Bool` は `false` が先）、和の sort の子の順で最初の atom を、整数なら最小の数を選ぶ。ただし TLA+ は選ぶ要素を決めないので、性質はどの要素が選ばれるかに依存させない。結果は値1つで、`winner = choose(b: best)` や `choose(n: free) + 1` と書ける。空集合から選ぶと TLC と同じ評価エラーになり、エラーより前に生成した状態の反例と到達だけが判定として残る。ほかの性質の判定は `error` になる。rprob と SAT は、ガードの `some best` などで空でないと分かる集合だけに答え、それ以外は対応外と答える。[同点の勝者を選ぶ例](../../fixtures/choose/tie-break.ideal)

`pending: set Nat` は未完了の世代番号を保持できる。追加は `union(pending, visitId)`、取り除くには `difference(pending, visitId)`、含まれるかは `1 in pending` と書く。整数の `+` と `-` は単一の値の算術に使う。[再訪モデル](../../examples/model-patterns/browser/navigation-activation.ideal)

`#seen` は登録と連番の組の数を返す。同じ連番が2つの登録に現れれば2件。`#keys(seen)` は登録の数。`effects = #seen` なら登録を増やしても式が増えない。Alloy は個数の上界が15を超えうる式を対応外として報告する。[再配送のモデル](../../examples/model-patterns/crash-recovery/decoder-identity.ideal)

`reachableFrom(roots, edges)` は根の集合を含み、辺を0回以上たどって到達できるノードを返す。辺の両端は同じ atom sort か、一方が他方に含まれる sort を使う。`next: Position -> lone EntryPosition` で根が `EntryPosition` なら、結果も `EntryPosition` の集合になる。原点から探す結果には原点も含まれる。空の根は空集合、空の辺は根の集合を返す。[式を使ったグラフの例](../../examples/model-patterns/worker-transfer/reachability-expression.ideal)

`closure(edges)` は1本以上の辺をたどれる順序対を返し、辺の始点・終点の型を保つ。`n.closure(edges)` は `n` から到達する集合で、`n` 自身は循環で戻れる場合に含む。開始点を常に含めるなら `reachableFrom(n, edges)` を使う。どの取得位置より後ろにあるかをパーティションごとに求めるには、`captured.closure(next)` と書ける。[スナップショットの復旧](../../examples/model-patterns/subscriptions/partition-snapshot.ideal)

`fact` は設定を制約し、`init` は初期状態を制約する。ブロックに条件を複数並べると、すべて成立することを要求する。条件の境目は `no published, (Prerequisite - ThresholdMet) in confirmed` のようにカンマでも表せる。次の条件が括弧で始まるとき、前の名前に続く呼び出しと区別できる。操作の右辺は遷移前の状態で評価し、更新は同時に反映する。代入を省いた変数は値を保つ。

```ideal
model Locking {
  entity Worker "ロックを取得する作業者"
  entity Lock "同時に一人だけが保持できる資源"
  enum Robot = Bot
  type Actor = Worker + Robot

  rel authorized: Lock -> set Actor
  var holder: Lock -> lone Actor
  fact { all l: Lock | some l.authorized }
  init { no holder }

  behavior acquire(a: Actor, l: Lock) {
    guard { a in l.authorized, no l.holder }
    update { holder = holder + l -> a }
  }
  behavior release(a: Actor, l: Lock) {
    guard { a in l.holder }
    update { holder = holder - l -> a }
  }

  invariant OnlyAuthorized { all l: Lock | l.holder in l.authorized }
  reachable Held { some holder }
  scope Worker = 1, Lock = 1
}
```

`OnlyAuthorized` は成立し、`Held` は取得操作1回で到達する。旧表記の `action` では条件と `holder' = 式` を同じブロックに書ける。

同じ条件で複数の項目を更新する場合は、`update` 内で枝をまとめられる。次の CAS は比較が成立したときだけ `current` を書き換え、結果はどちらの枝でも記録する。

```text
update {
  if { saved = current } then {
    current = Word { slot: C, tag: current.tag + 1 }
    result = Applied
  } else {
    result = Rejected
  }
}
```

`else` は省略できる。選んだ枝で代入しない変数は値を保ち、条件と各右辺は遷移前の状態を読む。条件を順に試すときは `else if { 条件 } then { … }` を続ける。`else { if { 条件 } then { … } … }` と同じ意味で、検査済みモデルと IR も同じになる。各腕に `expect unreachable` を置ける。

```text
update {
  if { color = Red } then {
    color = Green
  } else if { color = Green } then {
    color = Yellow
  } else {
    color = Red
  }
}
```

[CAS モデル](../../examples/model-patterns/aba/register.ideal)

高々一つの値を読むときは、`some` を先に書く。次の例では `request.captured` は `lone Nat` で、値がない要求には `apply` が有効にならない。

```text
behavior apply(request: Request) {
  guard { some request.captured and request.captured >= cursor }
  update { cursor = request.captured }
}
```

同じ指定を二つのガードに分けてもよい。条件式では成立側で使える。反対側や `or` の一方だけの条件からは単一値として扱えない。[再同期モデル](../../examples/model-patterns/lease/resync-order.ideal)

タブごとの保存版を `pending: Tab -> lone Nat` で表すと、`tab.pending` は1タブ分の読み取り、`pending ++ tab -> revision` はそのタブの版の設定・置換になる。削除はガードで `some tab.pending` を確認して `pending - tab -> tab.pending` と書く。数値比較で高々一つの値を読む場合は、その値より先に `some` を書く。欠けている場合、診断は比較する値の位置を指す。`scope_exit` が出たら、たとえば `scope Int = 0..2` に対して増分のガードが `revision < 2` になっているか確認する。[自動保存の完全な例](review.md#自動保存の小モデルで書いて確かめたこと)

値を選ぶ `if { 条件 } then 式 else 式` は、更新の右辺や不変条件の等式内に書ける。`label = (if { generation = Second } then B else A)` は、世代に対応するラベルを選んで比較する。有限 atom のこの例は SAT でも検査できる。[版ラベルのモデル](../../examples/model-patterns/worker-transfer/graph-version-reuse.ideal)

`derive matches = bool { localRevision = required, closed }` は、二つの条件がそろえば `true`、それ以外なら `false` を返す。条件を Bool 値にして、更新や導出値に使える。`=` を含まない条件は `bool { … }` なしで書ける（`derive closedNow = closed and required in applied`）。[受領記録の復旧](../../examples/model-patterns/crash-recovery/receipt-checkpoint.ideal)

操作を一度でも実行できるかは `idealis-check dead-code model.ideal`、引数の組ごとに確認するには `idealis-check dead-code model.ideal --instances acquire` を使う。宣言された有限型に含まれ、ガードで意図して拒否する入力も一覧に現れる。集合の式を型に書いた引数（`step(d: -k..k)`）は、探索したいずれかの状態で集合に含まれた値だけが現れる。[CLI と注文モデルの例](../idealis-check/README.md#dead-behavior)

## 複数の操作や性質で式を共有する

`derive` や `let` の定義の中で束縛した名前は、参照先の式と重なっても元の変数を指す。たとえば内側の候補集合と外側の選択式の両方で `select(candidate: Client | …)` と書ける。[最初に収まる要求の選択](../../examples/model-patterns/semaphore/weighted-first-fit.ideal)

モデル直下に `derive 名前 = 式` と書くと、設定や現在の状態から計算する式に名前を付けられる。他の導出式を使う場合は先に宣言する。下の `missing` は取得前後のそれぞれの状態で評価される。

```text
derive dependencies = forward + (OrderRow -> backedge)
derive missing = captured.closure(dependencies) - captured

transition FetchReducesOutstandingDependencies on fetch {
  after(missing) = before(missing) - row
}
```

`derive` の右辺は単一時点の式。`before` と `after` は性質で参照するときに指定する。参照箇所には式が展開され、探索する変数は増えない。JSON IR は導出名と式も保持する。`derive` の値の中で同じ計算を繰り返すときは、値の前に `let` を書く。操作の引数を使う計算は、操作の `update` の `let` で書ける。[依存行の復旧モデル](../../examples/model-patterns/subscriptions/partition-repair.ideal)

`idealis-check witness-step examples/model-patterns/subscriptions/partition-repair.ideal plan 'some after(missing)'` で、復旧計画を作った直後に不足行がある経路を探せる。`observation-pair` の観測・区別・通知条件でも導出名を使える。[通知を照合する例](../idealis-check/README.md#finding-a-pair-of-indistinguishable-snapshots)

引数を取る `derive 名前(引数: 型, …) = 式` は、呼び出しごとに実引数を引数の位置に置いた式になる（TLA+ の `Clamp(x, lo, hi) == …`）。ガード・更新・性質と、後に宣言した `derive` の本体から `clamp(target + n, 0, 4)` のように呼べる。本体が `bool { … }` か条件の導出は条件として書ける（`guard { no unpaid(m) }` と同じく `guard { mixed(m) }`）。検査済みモデルと JSON IR には呼び出しが残らないので、どの検査器も手で書き下したモデルと同じ判定を返す。[3つの例と書き下した版](../../fixtures/derive-params/select.ideal)

```text
derive clamp(x: Int, lo: Int, hi: Int) =
  if { x < lo } then lo else (if { x > hi } then hi else x)
derive unpaid(m: Month) =
  select(k: Month | k in m.before and k in published and k not in paid)
derive mixed(m: Month) = bool { some unpaid(m), some (m.before & paid) }

behavior raise(n: Int) {
  guard { n > 0, n < 3 }
  update { target = clamp(target + n, 0, 4) }
}
reachable Mixed { some m: Month | mixed(m) }
```

| 書くもの             | 意味                                                                                                                                                                                                                                                                                       |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `x: Int`・`m: Month` | 引数の型は操作の引数と同じく sort・enum・`Int`・`Nat`。実引数は値1つで、型が合わなければ型エラー。範囲の sort の引数には、範囲に入ると分かる整数も渡せる（`Wide = 1..5` の引数に `2`、`Slot = 1..3` の値、`n in Wide` と確かめた `n`。#438）。`Int` と `Nat` の引数には `scope Int` が要る |
| `s: set Slot`        | 集合を渡す引数。実引数はその sort の集合                                                                                                                                                                                                                                                   |
| `r: Kind -> one Int` | 関係を渡す引数。多重度（`one`・`lone`・`some`・`set`）を必ず書く。実引数は、すべてのキーに値があるか、値が高々1つかを式の形から調べる                                                                                                                                                      |
| 本体で読める名前     | 引数とモデルの名前だけ。呼び出し側の操作の引数・量化変数・`let` は読めない（`unknown name`）                                                                                                                                                                                               |
| 呼び出しの順序       | 本体から呼べるのは先に宣言した `derive` だけ。自分自身を呼ぶと `cannot be recursive`、後の宣言を呼ぶと `declared after it` のエラー。操作と性質からはどこで宣言した `derive` も呼べる                                                                                                      |
| 束縛の衝突           | 本体が束縛する名前と、呼び出し側の名前や実引数が読む名前が重なってもよい。本体の変数の名前を付け替えて、手で書き下した式と同じ意味にする（#394）                                                                                                                                           |
| 使えない場所         | `config` の固定と、`witness-step`・`observation-pair` の述語。本体の `if` と実引数の `if` は `branches` の分岐に出ない                                                                                                                                                                     |

長い値は、`let` で部分に名前を付けて書ける（#393）。`let` は値の前に並べ、前の `let` と引数を読める。空白・改行・カンマのどれで区切ってもよい。値が `-` で始まるときは、前の式の引き算と読まれないように、カンマを置く。[例](../../fixtures/derive-params/let.ideal)

```text
derive score(items: Kind -> one Int) =
  let total = sum(k: Kind | k.items)
  let spread = sum(k: Kind | if { k.items > 0 } then 1 else 0)
  if { spread = 3 } then total + spread else total
```

操作の前に「実行したらどうなるか」を調べるには、関係を引数に取る `derive` に変更後の関係を渡す。保存した値の規則と、変更後の値の規則を2回書かずに済む。[買い物の例](../../fixtures/what-if/shop.ideal)

```text
derive score(items: Kind -> one Int) = sum(k: Kind | k.items)

behavior buy(kind: Kind) {
  guard { score(owned ++ kind -> (kind.owned + 1)) <= 4 }
  update {
    let next = owned ++ kind -> (kind.owned + 1)
    owned = next
    total = score(next)
  }
}
invariant Capped { score(owned) <= 4 }
```

- `owned` が `one` なら、`owned ++ k -> e`・`map(k: Kind | e)`・`Kind -> e`（`e` は値1つ）も `one` として渡せる。`let` で名付けても変わらない。
- `withoutKeys(owned, k)` や一部のキーだけの `map` は `one` ではない。`lone` の引数で受け、`some k.items` で確かめてから読む。
- `kind.owned + 1` は `Int` なので、引数は `Kind -> one Nat` ではなく `Kind -> one Int` と宣言する。
- `all k: Kind | score(owned ++ k -> 1) …` のように、本体が束縛する名前を実引数が読んでもよい（#394）。

## 性質の選び方

| 知りたいこと                                       | 宣言                                                                                                                                                        |
| -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 初期状態を含む、到達可能なすべての状態で成立するか | `invariant 名前 { 条件 }`                                                                                                                                   |
| 条件を満たす状態にたどり着けるか                   | `reachable 名前 { 条件 }`                                                                                                                                   |
| どの状態からも、まだ条件を満たす状態へ行けるか     | `always reachable 名前 { 条件 }`。値ごとに問うなら `名前(d: Door)`。問わない状態は `unless { … }` で除く。[行ける道が残っているか](#行ける道が残っているか) |
| 完了前に実行できる操作が尽きないか                 | `deadlock 名前 unless { 完了条件 }`。[停止の性質](#停止の性質)                                                                                              |
| 有効な各操作の直前と直後を比較したい               | `transition 名前 { 条件 }`。式は `before(e)`・`after(e)` で時点を指定する。                                                                                 |
| 同じ式の値が操作をまたいで保たれるか               | `unchanged(e)` は `before(e) = after(e)` に展開する試作構文。引数には位相指定を含まない状態式を書く。                                                       |
| 条件が起きるまで別の条件が続くか                   | `unless 名前 { 前件 } { 続く条件 } { 終わりの条件 }`。終わりが必ず来ることも求めるなら `until`。[条件が続く間](#条件が続く間を書くunlessuntil)              |

```ideal
model Shipment {
  enum Carrier = Post | Courier
  variant Status = Ready | Shipped(Carrier)
  var status: one Status
  init { status = Ready() }

  behavior ship() {
    guard { is(status, Ready) }
    update { status = Shipped(Post) }
  }
  behavior reroute() {
    guard { status = Shipped(Post) }
    update { status = Shipped(Courier) }
  }

  invariant HasCarrier { is(status, Shipped) implies some payload(status, Shipped) }
  reachable CanShip { is(status, Shipped) }
  transition KeepsTracking {
    (is(before(status), Shipped) and is(after(status), Shipped))
      implies unchanged(payload(status, Shipped))
  }
  scope steps = 4
}
```

この例では `reroute` が配送方法を書き換える。各状態に配送方法は入っているため `HasCarrier` は成立する。 `CanShip` は1手で到達し、`KeepsTracking` は `ship`、`reroute` の2手で違反する。

idealis 自身の採用モデルでは、`unchanged(current)` で同じ版の遷移を選び、採用済みなら `unchanged(adopted)` で保持を求める。改版は採用を解除する条件として別に検査する。[idealis の採用モデル](../../spec/models/evidence-adoption.ideal) · [採用を保持する規則](../../spec/rmodel-design.md#rmodel-adoption-lifetime)

検査器比較では、量化した版 `r` と検査器 `c` に対して `unchanged(c & r.completed)` を書く。その組の完了状態だけを比較するので、別の組の結果は追加できる。性能測定では、改善を発行する操作で `unchanged(confirmed)` を求める。[検査器比較](../../spec/models/checker-comparison.ideal) · [測定の発行](../../spec/models/measurement-gate.ideal)

配送の操作だけで成り立つ規則は `on deliver` で指定する。`request` は `deliver(request: Request)` の引数。

```text
transition RetryPreservesEffect on deliver {
  request in before(receipts) implies unchanged(request.effects)
}
```

[再送のモデル](../../examples/model-patterns/retry/delivery.ideal)

前状態で読んだ値を後状態のキーに使う場合は、`transition` の先頭で `let` を使える。たとえば候補がスロット内のチケットと一致した場合、後状態ではそのチケットの取得者に読み手が含まれる。

```text
transition FreshCandidateClaimsItsTicket on claim {
  let candidate = before(reader.observed)
  (some candidate and candidate = before(reader.observed.location.cells))
    implies reader in candidate.after(claimed)
}
```

`candidate.after(claimed)` は前状態で読んだ候補を後状態の `claimed` と結合する。`candidate.before(claimed)` と書けば前状態と結合する。操作の引数でも同じで、`a.after(load)` と書ける。`let` は本体の先頭に1行に1つずつ置き、その後に条件を改行かカンマで並べる。条件はすべて満たす意味になる。

```text
transition MoveClearsSource on move {
  let source = before(item.place)
  item not in source.after(contents)
  item in target.after(contents)
}
```

`let` を使わず `before(reader.observed).after(claimed)` とも書ける。束縛名は手の前の値で、`after(...)` の中に置いても手の前の値のまま読む（`after(candidate.claimed)` は `candidate.after(claimed)` と同じ）。`before(...)` の中には置けない。`some candidate` は候補が空の場合に含意の前提が成立するのを防ぐ。[リングのスロット再利用](../../examples/model-patterns/worker-deque/ring-reuse.ideal)

`unchanged(#members)` は要素数の保持を表す。たとえば集合を `{A}` から `{B}` に入れ替えても要素数は1のまま。その遷移で `unchanged(members)` は破れる。

### 停止の性質

```ideal
model RepeatedRead {
  enum Handler = A | B
  var reads: set Handler
  var ti: one Nat
  init { no reads, ti = 0 }

  // The trace reads A twice; read refuses a handler it has already read.
  behavior read(h: Handler) {
    guard { h not in reads, ti < 2, h = A }
    update {
      reads = reads + h
      ti = ti + 1
    }
  }

  deadlock TraceStuck expect violated unless { ti = 2 }
  deadlock Halts expect violated
  scope Int = 0..3
}
```

`TraceStuck` は `read(A)` の1手で止まる状態を返す。構成ごとに期待を変えるときは `config repeats { … } expect { TraceStuck violated }` と書く。

`deadlock 名前 unless { 条件 }` は、到達できるどの状態でも、ある操作が有効か `unless` の条件が成り立つことを検査する。操作が有効とは、ある引数でその操作のガードがすべて成り立つこと。同じ状態を返す操作や、範囲外・宣言違反になる操作も有効に数える。`unless` を省くと、有効な操作がない状態はすべて違反になる。`unless { … }` の条件の区切りは `invariant` と同じ。判定は `invariant` と同じく `holds`・`violated`・`empty`・`unknown` で、`expect` と構成の `expect` には `holds` か `violated` を書く。`violated` の経路は `idealis-check witness model.ideal 名前`（構成のあるモデルは `--config`）で取り出す。

参照評価器・explicit・rprob が答え、SAT は `the SAT lowering does not compile deadlock properties` で対応外。`scope steps` の深さの上限では答えないので、全探索が予算切れ・範囲外（`scope_exit`）・宣言違反（`declaration_violation`）で終われば `unknown` のまま。`idealis-check deadlock --unless 完了条件` は同じ問いで、性質の `violated` が CLI の `reachable`、`holds` が `unreachable` に当たる。同じ状態を返す操作を有効に数えない `--ignore-stutter` は CLI だけにある。部品（`export model`）の中の `deadlock Stuck` は、部品の `invariant` と同じくインスタンスの名前空間に移って `fc_Stuck` になり、構成の `expect` では `fc.Stuck` と書く。部品の中に書いても、合成したモデル全体で有効な操作がなく `unless` が偽の状態を探す。[トレースのモデル](../../fixtures/deadlock/trace-replay.ideal)

### 行ける道が残っているか

```ideal
model Quest {
  var gold: one Nat
  var won: one Bool
  init { gold = 2, won = false }

  behavior spend() { guard { gold > 0, not won } update { gold = gold - 1 } }
  behavior wait() { guard { not won } update { gold = gold } }
  behavior win() { guard { gold > 1 } update { won = true } }

  reachable Win { won }
  deadlock Stuck unless { won }
  always reachable Winnable expect violated { won }
  scope Int = 0..2
}
```

金を使い切ると、もう勝てない。`Win` は勝つ道が1本あるので `reachable`、`Stuck` は `wait` がいつも打てるので `holds` になり、どちらも詰みを知らせない。`Winnable` は `spend` の1手で `violated` になる。

`always reachable 名前 { 条件 }` は、到達できるどの状態からも、条件を満たす状態へ0手以上で行けることを検査する（#441）。判定は `holds`・`violated`・`empty`・`unknown` で、`expect` と構成の `expect` には `holds` か `violated` を書く。`violated` の `depth` は、行けない状態のうち最も近いものまでの手の数で、`detail` に行けない状態の数が付く（`2 of the states found have no path to the condition`）。経路は `idealis-check witness model.ideal 名前` で取り出す。

| 似た性質                        | 違い                                                                                             |
| ------------------------------- | ------------------------------------------------------------------------------------------------ |
| `reachable 名前 { 条件 }`       | 初期状態から行ける道が1本あればよい。その道を外れた後のことは問わない                            |
| `deadlock 名前 unless { 条件 }` | 打てる手が1つもない状態だけを探す。何も進まない手や、同じ所を回る手が残る詰みは見つけない        |
| `eventually 名前 { 条件 }`      | すべての実行がいつか条件を満たすことを求める。道が残っていても、その道を選ばない実行が反例になる |

- 公平性（`fairness`・`with`）は読まない。道があるかだけを問うので、答えに関係しない。
- 条件を満たした後の状態からも、もう一度行けることを求める。勝ちと負けの両方で終わるゲームでは、負けた後の状態が反例になるので、下の `unless` で除く。`always reachable Ends { won or lost }` は、どの状態からもどちらかの終わりへ行けることを検査し、勝てなくなる手は知らせない。
- 参照評価器と explicit と rprob が答える（rprob は #449）。SAT は `the SAT lowering does not compile always reachable properties` で、この性質だけ対応外になる。
- 整数の範囲の外に出る手と、宣言に反する手がある状態は、行けるかもしれない状態として数える。それでも行けない状態があれば `violated`、なければ `unknown`（`scope_exit`・`declaration_violation`）。`scope steps` の深さの上限では答えない。
- `always` は予約語ではない。同じ行の次の語が `reachable` のときだけ、性質の始まりとして読む。

問わなくてよい状態は、条件の後の `unless { … }` で除く（#442）。次の性質は「負けていない限り、いつでも勝てる」と読む。

```text
always reachable Winnable { won } unless { lost }
```

- `unless` の条件が成り立つ状態は、条件へ行けなくても反例にせず、`detail` の数にも入れない（``2 of the states found have no path to the condition, not counting those `unless` leaves out``）。
- 決めるのは、どの状態に問うかだけ。条件への道は、除いた状態を通ってもよい。負けた後にやり直して勝てるなら、負ける前の状態からも行けると数える。
- `unless` の条件は、条件へ行けない状態でだけ評価する。評価エラーになった状態は反例にせず、ほかに反例がなければエラーを返す。
- `unless` の後に名前を書くと、時相の性質 `unless 名前 { … } { … } { … }` になる。

値ごとに問うときは、名前の後に引数を書く（#443）。気密室の扉は同時に2つ開けないとして、次の性質は「どの扉も、どの状態からでもまた開けられる」と読む。

```text
always reachable Opens(d: Door) { d in open }
```

- 引数の値1つと状態1つの組のうち、どれか1つでも道がなければ `violated`。`always reachable AllOpen { all d: Door | d in open }` は「全部が同時に開いた状態へ行けるか」、`{ some open }` は「どれかが開くか」という別の問いになる。
- 反例は手の数が最も少ない状態。同じ手の数なら、型の順で先の値を選ぶ。どの値の反例かは、`idealis-check` の答えと `witness` の出力の `args`（`{"d": "Inner"}`）に入る。`detail` は `with d = Inner, 2 of the states found have no path to the condition; 1 of the 2 values of d has such a state` で、状態の数は `args` の値についての数。
- 道がない値は、答えの `lacking` にすべて並ぶ（#448）。`{"args": {"d": "Inner"}, "depth": 2, "states": 2}` の形で、手の数の少ない順、同じなら型の順。1,000 を超えた分は `detail` の数にだけ入る。2つ目以降の値の手順は `witness MODEL Opens --args '{"d":"Inner"}'` で取り出す。その値に道があれば `holds`。
- 引数の型は、個体・`enum`・範囲の型・`Int`・`Nat`・`Bool`・それらだけのレコード。式の集合は書けない。`(d in locked)` の代わりに `(d: Door)` と書き、`unless { d not in locked }` で除く。
- `unless` の条件でも引数を読める。`always reachable Opens(d: Door) { d in open } unless { d in jammed }` は、故障した扉だけを除く。
- 引数の型に値が1つもない構成では `holds`。
- 参照評価器は、状態と値の組が 2,000,000（`witness` では `--max-arguments`）を超えると、この性質だけ `unknown`（`arguments`）にする。explicit は値が 4,096 を超える性質を対応外にする。rprob は値が 2,000,000 までで、多くの値をすべての状態で読まずに決めるので、大きいモデルでは `--checker rprob` を使う（#449、#451）。どれも、同じモデルのほかの性質には答える。
- 上限に達する前に道のない値が見つかっていれば、`violated` と答える（#451）。`detail` は `at least 896 of the 1331 values of (a, b, c) have such a state` と書き、`diagnostics` に `arguments` の上限が付く。残りの値にも道がないことや、もっと近い状態で道がないことがありうる。

[構成で判定が変わるクエスト](../../fixtures/always-reachable/quest.ideal) · [負けのあるクエスト](../../fixtures/always-reachable/defeat.ideal) · [扉ごとに問う気密室](../../fixtures/always-reachable/airlock.ideal)

## 値を扱う

`data Amount = Nat` は `Amount(1)` で構築し、`amount.value` で中の値を読みます。`Amount` が来ると決まっている位置（フィールドの値 `Request { amount: 1, … }`、`Amount` の `var` への代入、`=`・`!=` の右辺 `amount = 1`）では、整数リテラルをそのまま書け、`Amount(1)` と同じ意味になります。大小の比較と計算は `amount.value` で読みます。同じ `Nat` を包む `Fee` とは別の型です。複数の値をまとめるときは `data Request = { amount: Amount, fee: Fee }` と書きます。旧い綴りの `record Request { amount: Amount, fee: Fee }` は誤りで、`idealis-check upgrade ファイル` が `data` に書き換えます。[支払申請のモデル](../../examples/model-patterns/payment-data/payment.ideal)

`data Amount = Nat where { value <= 1000 }` は支払額の上限を定義します。`Int` を土台にして `data Level = Int where { value >= 0, value <= 2 }` とも書け、`Nat where { value <= 2 }` と同じ値をとります。`Int` で `value >= 0` を省くと、`scope Int` の範囲の負の値も含みます。どちらで書いても検査の結果は同じなので、0以上の値なら短い `Nat` で書けば足ります。申請全体なら `data Request = { amount: Amount, fee: Fee } where { fee.value <= amount.value }` と書きます。試作では `Int`・`Nat` のフィールドを整数リテラルか別の数値フィールドと比較でき、複数の比較を `and` またはカンマで連ねられます。同じ向きの比較は `0 <= value <= 2` と並べられ、`0 <= value, value <= 2` と同じです。`scope Int = 0..2` は探索時に使う整数だけを指定します。[範囲付きの支払申請](../../examples/model-patterns/payment-data/payment-refined.ideal)

レコードのフィールド名は型ごとに扱う。`Amount { units: Nat }` と `Receipt { units: Nat }` のように同じ名前を使える。`receipt.units` は左辺の型からフィールドを選ぶ。

レコードは `Slot { start: s, end: e }` のようにフィールド名と値で構築する。フィールドの区切りはカンマで、末尾にもカンマを置ける。構築子には式も渡せる（`Hour(slot.end.value - 1)`）。`guard { some slot }` の後なら、`lone` の `slot` のフィールドを単一の値として読み、構築に使える（`Slot { start: slot.start, end: … }`）。`variant` の `payload` とは違う。`lone` の変数を空にするには `slot = none` と書く。`slot.end = …` とフィールドへは代入できない（構文エラー）。一部のフィールドだけを替えるときは `slot = slot with { end: Hour(0) }` と書き、書かないフィールドは `slot` から写す。`slot = Slot { start: slot.start, end: Hour(0) }` と同じ意味になる。

二つ以上の値で引く表や盤面は、レコードをキーにする。`data Cell = { x: Nat, y: Nat }` と `var board: Cell -> lone Piece` で、1マスに駒は高々1つ。`Cell { x: x, y: y }.board` で読み、`board[Cell { x: x, y: y }] = p` で置く。`keys(board)`・`withoutKeys`・`map` もそのまま使える。キーのフィールドに書けるのは個体・`Bool`・`Int`・`Nat`・範囲の型と、それらだけのレコード。座標を `entity Axis = 0..size - 1` にするとマスの集合が決まるので、`var board: Cell -> one Mark` と `all c: Cell | …` が書け、盤の外の `Cell` を保存する手は `Declarations` の違反になる（[例](../../fixtures/record-keys/grid.ideal)）。

- フィールドがすべて個体・`Bool`・範囲の型のレコード（`data Rank = { kind: Kind, star: Star }`）は値の集合が決まるので、`rel damage: Rank -> one Nat` のように全部のキーに値を持たせられる。`all r: Rank | …`・`map(r: Rank | …)`・`sum(r: Rank | …)` と、集合としての `Rank` も使える。[例](../../fixtures/record-keys/damage.ideal)
- `Int` か `Nat` のフィールドがあると、右に `one` と `some` は書けない（すべての整数に値が要ることになるため）。`lone` か `set` を使い、範囲は `all x: 0..size - 1, y: 0..size - 1 | …` と書く。`size` を `const` にすれば構成ごとに盤面の大きさを変えられる。[例](../../fixtures/record-keys/board.ideal)
- `scope Int` の外の整数を含むキーを保存すると、値のときと同じく `unknown`（`scope_exit`）、`where` に反するキーは `Declarations` の違反になる。rprob は、`n + 1` のように計算したフィールドを持つキーを対応外と答える。
- JSON では、キーはレコードを宣言順・空白なしで書いた文字列（`"{\"kind\":\"Tank\",\"star\":\"One\"}"`）。Rust・TypeScript・Go・MoonBit の生成はまだ対応しない。

`where` は値の型の定義域を決める。引数の型が `Slot` なら、探索するのは `where` を満たす値だけ。別々の引数（`book(s: Hour, e: Hour)`）から `where` に反する `Slot` を構築する更新は除かれず、`Declarations` が `violated` になる（「宣言に反する更新」と同じく、その先は探索しない）。受け付けない入力は guard に同じ比較を書いて拒否する（`guard { no slot, s.value <= e.value }`）。構築子で `where` の外の値を作る更新も同じで、`Hour(4)` が `scope Int` の範囲内なら `Declarations` が `violated`、範囲外なら `scope_exit` で `unknown` になる。

`lone` のレコードとの等値比較（`slot = Slot { … }`、`slot.start = Hour(0)`）には `some` は要らない。空なら等式が偽になる。`lone` のレコードを数値比較に使うときは、存在を先に確認する。例として `some accepted implies accepted.revision >= minimum` がある。連言では `some accepted and accepted.revision >= minimum` の順に書く。遷移の更新後を読むときは `some after(accepted)` で更新後の存在を確認する。

導出した関係から読むときは、`guard { one label.latest }` で結果がちょうど一値と確認できる。`++` や `map` で作り、キーごとの値が高々1つと分かる関係なら、`some` でもよい。更新では `at(snapshots, label.latest)` の添字に使える。[名前付きセーブポイント](../../examples/model-patterns/sqlite-transactions/savepoint-named.ideal)

`variant` はタグごとに必要な値が異なる場合に使う。注文では未処理を `Pending()`、確定を `Captured(Receipt { units: 2 })` と書く。`payload(order.payment, Captured)` は、注文のタグが `Captured` のとき領収書を返し、別のタグのとき空になる。

`payload` の結果は高々1つの値なので、構築子に渡すときや計算に使うときは、先にタグを確かめる（#396）。`guard { is(status, Shipped) }` の後の更新、`if { is(status, Shipped) }` の `then`、`match status { Shipped(c) => … }` の腕では、値が1つあると分かる。`behavior deliver() { guard { is(status, Shipped) } update { status = Delivered(payload(status, Shipped)) } }` と書け、確かめなければ型エラー（`expected one Carrier`）。`some payload(status, Shipped)` では確かめたことにならない。条件や等値の比較には `payload` をそのまま書ける。[注文モデル](../../examples/model-patterns/checkout/checkout.ideal)

| 書きたいもの           | 書き方                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 整数、自然数、真偽値   | `Int`、`Nat`、`Bool`。整数範囲は `scope Int = 0..2`。 `Nat` はその範囲の0以上の部分を使う。                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| フィールド付きの値     | `data Entry = { units: Nat }`、`Entry { units: 1 }`、`e.units`。操作引数が `units` でも、`e.units` は `Entry` のフィールドを読む。値の集合は `var seen: set Entry`・`rel allowed: set Entry` と書き、`seen + e`・`seen - e`・`e in seen`・`#seen` を使う（SAT は値を扱わず `unsupported`）。状態から計算した値を加える `seen + Entry { units: count + 1 }` は rprob も答えるが、条件や差の中の計算した値（`Entry { units: count + 1 } in seen`）は rprob では `unsupported`。個体から値の集合への関係（`Run -> set Entry`）は書けない。                                                                                                                                                                                                                                                                                          |
| タグと任意のペイロード | `variant Status = Ready \| Shipped(Carrier)`、`Ready()`、`Shipped(Post)`、`is(status, Shipped)`、`payload(status, Shipped)`。引数のないタグも値は `Ready()` と括弧を付ける（`Ready` だけでは `unknown name`）。`is` の第2引数はタグ名だけ。`payload` は高々1つの値で、構築子に渡すには先にタグを確かめる（下の段落）                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 有限列                 | `sequence Journal = Entry, max = 2`（`max` は32まで、`--limit sequence` で変えられる）、`Journal[]`、`append(log, e)`、`tail(log)`、`take(log, 2)`、`removeAt(log, 1)`、`removeAll(log, ids)`、`len(log)`、`at(log, 0)`、`elements(log)`。添字は0始まり。`elements(log)` は要素の集合で、`t in elements(log)`、`no served & elements(log)`、`#elements(log) = len(log)`（重複がない）のように集合として使う。1つの列に書いた `#log`・`some log`・`no log` は、列があるかどうかを聞くだけで長さを見ないので型エラー（#459）。長さは `len(log)`、空かどうかは `len(log) = 0` と書く。列の集合（`#seen`）と、ない場合もある列（`some at(rows, 0)`）には使える。`removeAt(log, i)` は `i` 番目を除き、残りの順を保つ（範囲外の `i` なら列は変わらない）。`removeAll(log, ids)` は `ids` に含まれる要素をすべて除き、残りの順を保つ。 |

```ideal
model SmallJournal {
  data Entry = { units: Nat }
  sequence Journal = Entry, max = 2

  var log: one Journal
  init { log = Journal[] }
  behavior appendEntry(e: Entry) {
    guard { len(log) < 2, e.units > 0 }
    update { log = append(log, e) }
  }

  invariant Bounded { len(log) <= 2 }
  reachable FirstEntry { at(log, 0) = Entry { units: 1 } }
  scope Int = 0..2, steps = 3
}
```

`tail(log)` は先頭を取り除き、空列には空列を返す。`removeAt(log, i)` は指定位置の1件を取り除き、範囲外なら列を保つ。[FIFO の例](../../examples/model-patterns/fifo/model.project.ideal)

`some i: Nat | at(log, i) = entry` は、`scope Int` の非負部分に含まれる添字を検索する。整数全体の指定範囲を使うなら `i: Int` と書く。添字が範囲外なら `at` は空になる。`all`・`some`・`select` の束縛に書いた `Int` と `Nat` は `scope Int` の整数を表すので、判定は `scope Int` によって変わる（`all i: Nat | i < 4` は `scope Int = 0..3` で成立し、`0..4` で違反）。TLA+ の `Nat` は無限集合で、TLC はこの量化を列挙できずに止まる。範囲を明示するなら `some i: 0..len(log) - 1 | …` と書く。[最初に収まる要求の選択](../../examples/model-patterns/semaphore/weighted-first-fit.ideal)

`guard { some at(log, 0) }` を置くと、`update` の `let first = at(log, 0)` を単一の値として扱える。タグ付きの要素なら `is(first, Tag)` で分岐できる。集合に加えるだけなら `let` は要らず、`served = served + at(line, 0)` と書ける（列が空なら何も加えない）。[終了マーカーの例](../../examples/model-patterns/subscriptions/delivery-ticket-drain.ideal)

`Bounded` は成立し、`FirstEntry` は追加1回で到達する。 `scope` は有限モデルの範囲を決める。SAT の経路長は `idealis-check <model> --checker sat --sat-steps N` で指定する。省略時は既定の4遷移を使う。`scope steps = N` は SAT の経路長で、ほかの検査器が探しきれないときの深さの上限にもなる（[`scope steps` が効く検査器](#scope-steps-が効く検査器)）。エンジンごとの対応範囲と探索予算は個別に確認する。[対応範囲](SUPPORT.md)

`init` で一度も触れない `var` は、型が許すどの値からでも始まる（自由な初期値）。書き忘れと区別できないので、`idealis-check` は `init does not mention var x` の警告を標準エラーに書く。検査の結果と終了コードは変わらない。初期値を `init { calls = Invocations[] }` のような閉じた式で固定すると、参照評価器は値域全体を展開せずにその値から進める。4種類・長さ4の列では341通りのうち空列から始め、1手で4件のバッチに到達した。自由な初期値は探索予算を使う。値域の実体化上限に達したものは、探索の完了と区別して報告される。`config` や `fact` で固定した `rel` の型は上限を超えても explicit が答える（記録したトレースの再生など）。同じ型を操作の引数・固定しない `rel`・`var` に使うと、explicit は `… exceeds the TLA+ value materialization limit` を返す。[I/O バッチ](../../examples/model-patterns/node-event-loop/nested-io-batch.ideal)

初期値は `rel`・`const` や別の `var` から計算してもよい（#389）。`init { hp = map(u: Unit | u.kind.base) }`、`init { all u: Unit | u.hp = u.kind.base }`、enum の全メンバーの `A.hp = …` のどれも、候補を列挙せず、構成ごとに1回計算する。書く順序は問わない。`init` のほかの条件も成り立つ初期状態だけが残るので、計算した値が `scope Int` の外に出る構成には初期状態がない（更新と違い、違反にはならない）。範囲（`u.hp <= 9` など）だけを書いた `var` は自由な初期値で、候補が多いと参照評価器は `hp has 63 possible tuples, more than 20, and init does not give its value` と断る。`set`・`some` なら rprob も同じ文で断る。[例](../../fixtures/computed-start/party.ideal)

## 進行性と公平性

`eventually 名前 { 条件 }` はいつか条件を満たすことを求める。 `eventually always 名前 { 条件 }` は、ある時点から先ずっと条件を満たすことを求める（TLA+ の `<>[]P`）。条件が偽になる状態を繰り返し通る公平な実行か、条件が偽の状態で止まる実行が反例になる。`with`・`expect`・引数は `eventually` と同じ位置に書く。 `leads_to 名前(c: Client) { 前件 } { 後件 }` は、前件が成立するたびに後件がいずれ成立することを求める。 `fairness weak serve` は実行可能な状態が続く操作に、`fairness strong serve` は実行可能になる機会が繰り返しある操作に公平性を課す。各性質の `with { ... }` は既定の公平性を置き換える。 `with {}` で空にできる。

`strong acquire` は、取得できる worker が繰り返し現れるなら、誰かが取得し続けるという前提。`strong acquire(*)` は、取得できる機会が繰り返しある各引数の組に、その前提を課す。二つの worker が同じロックを取り合うモデルで違いを検査した。[取り合いと FIFO のモデル](../../examples/model-patterns/README.md)

```ideal
model Service {
  entity Client
  var waiting: set Client
  var served: set Client
  init { no waiting, no served }

  behavior request(c: Client) {
    guard { c not in waiting, c not in served }
    update { waiting = waiting + c }
  }
  behavior serve(c: Client) {
    guard { c in waiting }
    update {
      waiting = waiting - c
      served = served + c
    }
  }

  fairness weak request
  fairness weak serve
  eventually FirstService { some served }
  leads_to ServesWaiting(c: Client) with { weak serve } { c in waiting } { c in served }
  leads_to MayStarve(c: Client) with {} { c in waiting } { c in served }
  scope Client = 1, steps = 4
}
```

`FirstService` と `ServesWaiting` はそれぞれの公平性の下で成立する。 `MayStarve` には受付後に永遠に待たせる反例がある。時相の性質は TLA+ へ変換して検査する。

### 条件が続く間を書く（`unless`・`until`）

`unless 名前 { 前件 } { 続く条件 } { 終わりの条件 }` は、前件が成り立った状態から、終わりの条件が成り立つ状態の直前まで、続く条件が成り立ち続けることを求める（LTL の `[](前件 => (続く条件 W 終わりの条件))`）。前件が成り立つ状態そのものも数え、その状態で終わりの条件が成り立てば何も求めない。終わりの条件が来なくてもよい。安全性なので公平性を読まず、反例は続く条件が偽になる状態への有限の経路（`witness` の `trace` に `loopStart` がない）。`until 名前 { 前件 } { 続く条件 } { 終わりの条件 }` は、それに加えて終わりの条件がいつか成り立つことを求める（`[](前件 => (続く条件 U 終わりの条件))`、`unless` と `leads_to { 前件 } { 終わりの条件 }` を合わせたもの）。こちらは `with` と `fairness` を読み、反例は lasso。引数・`expect`・`with` は `leads_to` と同じ位置に書き、引数の組ごとに別々に待つ。ゴースト変数と `transition` の性質で書いていた「X が起きるまで Y が成り立ち続ける」を、そのまま書ける（#323）。

```ideal
model Requests {
  enum Phase = Idle | Waiting | Served | Dropped
  var phase: one Phase
  init { phase = Idle }

  behavior request() {
    guard { phase = Idle }
    update { phase = Waiting }
  }
  behavior serve() {
    guard { phase = Waiting }
    update { phase = Served }
  }
  behavior drop() {
    guard { phase = Waiting }
    update { phase = Dropped }
  }

  // 待ち状態は、処理されるか破棄されるまで続く
  unless WaitsUntilDone { phase = Waiting } { phase = Waiting } { phase in Served + Dropped }
  // drop が処理せずに待ちを終える
  unless WaitsUntilServed expect violated { phase = Waiting } { phase = Waiting } { phase = Served }
  // 待ちはいつか終わる
  until ServedInTime with { weak serve } { phase = Waiting } { phase = Waiting } { phase in Served + Dropped }
  until ServedWithoutFairness expect violated with {} { phase = Waiting } { phase = Waiting } { phase in Served + Dropped }
}
```

`WaitsUntilServed` の反例は `request, drop` の2手、`ServedWithoutFairness` の反例は待ちのまま足踏みする lasso。

explicit と rprob が答え、SAT は `unless` と公平性のない `until` にだけ `steps` までの範囲で答える。参照評価器は対応外。`until` の安全性の側の違反は、explicit が lasso、rprob と SAT が有限の経路で返す。explicit は、その問いの TLA+ にだけ、前件が成り立ってから終わりの条件がまだ来ていない引数の組を記録する変数を足して検査する。公平性はモデルの状態だけを見るので、この変数だけが変わる手は操作が起きたと数えない。`deadlock 名前 unless { … }` の `unless` はこれまでどおり。[試験](../idealis-check/tests/until.rs)

## 同じ部品を二度つなぐ

部品は `export model 名前 { … }` で書き、構成のモデルで `instance` と `connect` を使って組み合わせる。部品の中は普通のモデルと同じ書き方で、名前に `@` は要らない。[部品の接続例](../../fixtures/composition/stores/system.ideal)

```ideal
// storage.ideal
import { Request } from "./types.ideal"

export model Storage {
  port write receipt: Request -> lone Nat
  var head: one Nat
  init { head = 0 }
  export behavior commit(request: Request) { … }
  invariant WithinHead { … }
  reachable CanCommit { some receipt }
  guarantee WithinHead
  exercise CanCommit
}
```

```ideal
// system.ideal
model Stores {
  import { Request } from "./types.ideal"
  import { Storage } from "./storage.ideal"
  import { Delivery } from "./delivery.ideal"

  var eastReceipt: Request -> lone Nat
  init { no eastReceipt }

  instance east = Storage
  instance eastDelivery = Delivery
  connect east.receipt <- eastReceipt
  connect eastDelivery.receipt <- eastReceipt

  invariant HeadBounded { east.head <= 2 }
  scope Int = 0..3, steps = 6
}
```

| 書くもの                                   | 意味                                                                                                                                                                                                                                                             |
| ------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `export enum Request = …`                  | ほかのファイルから `import { Request } from "./types.ideal"` で読める型。`enum`・`variant`・`data`・`record`・`sequence`・`type`・`sig`・`entity` に付けられる。`export` のない名前を取り込むと `does not export` のエラー                                       |
| `import "./locks.ideal"`                   | 名前を挙げずに、断片のファイルを同じモデルにそのまま加える（`model` の行のない断片）。取り込んだ `data` の値の型はどちらの `import` でもリテラル（`Event { op: 1 }`）で作れる                                                                                    |
| `const cap: one Nat`（部品の中）           | インスタンスごとの定数。構成のモデルの各構成が `east.cap = 1` で固定し、固定しなければ `const east.cap is not pinned` のエラー。[例](../../fixtures/constants/composition/system.ideal)                                                                          |
| `export model Storage { … }`               | 部品。中に `var`・`init`・`behavior`・性質を書く。`scope` と `model` の行は書かない                                                                                                                                                                              |
| 部品と根のモデルを一つのファイルに         | `export model Cap { … }` のあとに `model CapAlone` と書けば、そのファイルは単独でも検査でき、ほかのファイルからは `import { Cap }` で部品だけを取り込める。取り込む側が読むのは最初の根の `model` より前だけ。[例](../../fixtures/models/extends/trace.ideal)    |
| `port read x: 形` / `port write x: 形`     | 部品が外から読む状態と、書き込む状態。形は `var` と同じ（`one Nat`、`Request -> lone Nat`）。`write` のポートは読むこともできる                                                                                                                                  |
| `export behavior commit(…)`                | 公開する操作。接続後は `east_commit` になり、`generate … --public` の対象になる。単独の手になるかは `export` ではなく `instance … steps` で決まる                                                                                                                |
| `guarantee A, B`・`assume C`・`exercise D` | 部品の動作契約。`idealis-check contracts system.ideal` で、接続後の状態で検査する                                                                                                                                                                                |
| `instance east = Storage`                  | 部品を名前空間 `east` で使う。同じ部品を `west` でも使える。部品の `head` と `commit` は `east_head` と `east_commit`、性質 `WithinHead` は `east_WithinHead` として検査される                                                                                   |
| `connect east.receipt <- eastReceipt`      | ポートを構成の共有変数につなぐ。すべてのポートをつなぐ（つながないと `is missing port`）。共有変数ごとに書き込みのポートは1つ。読み取りのポートは、ほかの部品の状態（`connect audit.head <- east.head`）や、`config` で固定する構成のモデルの `rel` にもつなげる |
| `east.head`（構成のモデルの中）            | 部品の状態や性質を名前空間つきで読む                                                                                                                                                                                                                             |
| `env.reading(true)`（構成のモデルの中）    | 部品の `derive` を名前空間つきで呼ぶ。引数のある `derive` には値を渡す。性質の中にも、`includes` の実引数（`includes w.tick(env.reading(true))`）にも書ける。[例](../../fixtures/composition/timed-wait/watch.ideal)                                             |
| `localization { required = [ja] }`         | 構成のモデルに翻訳の要件（`fallback = [en, ja]` も書ける）を指定する。仕様は構成を指さず、仕様の `model` が構成を指す。仕様を使うコマンドには `--spec` で渡す                                                                                                    |

部品の性質は、接続後の状態で検査される。読み取りのポートの値をほかの部品が書き換えれば、その部品の `invariant` も `violated` になりうる。判定がつなぎ方で決まる部品の性質の期待は、部品の中ではなく部品を置く行に `instance east = Worker expect { WithinHead violated }` と書く。部品の中で `expect` を書いた性質には書けない。構成ごとに判定が変わるときは、根のモデルの構成に `config wired { … } expect { east.WithinHead violated }` と書く。部品の中から、自分の変数とポート以外の状態は読めず、ポートが `read` なら書けない（`cannot write`）。エラーの位置は部品のファイルの行を指す。

以前の `.project.json`・`.rmodel.json`・`.component.json` は誤りで、構成を `.ideal` で書く。

## 操作の結果を返す

`behavior` の引数の後に `-> 名前: 型`、本体の最後に `return 値` を書くと、その操作は呼び出し側に値を返す（#395）。`conform` は、実装が返した値もモデルと比べる。結果のための変数を状態に足さなくてよい。[店の例](../../fixtures/results/shop.ideal)

```ideal
model Shop {
  enum Item = Bow | Sword
  var gold: one Nat
  var owned: set Item
  init { gold = 3, no owned }
  derive price(item: Item) = match item { Bow => 1  Sword => 2 }

  behavior offer(item: Item) -> bought: Bool {
    guard { item not in owned }
    update {
      if { gold >= price(item) } then { gold = gold - price(item), owned = owned + item }
    }
    return gold >= price(item)
  }
  behavior sell(item: Item) -> left: Nat {
    guard { item in owned }
    update { gold = gold + price(item), owned = owned - item }
    return gold'
  }
  transition PaidWhenBought on offer { bought iff item in after(owned) }
  scope Int = 0..5
}
```

| 書くもの                                | 意味                                                                                                                |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `-> bought: Bool`                       | 値を1つ返す。空でありうる式や集合は `needs one value` のエラー                                                      |
| `-> before: lone Item`                  | 値が1つか、なし                                                                                                     |
| `-> unsold: set Item`                   | 値の集合                                                                                                            |
| `return gold`                           | 手の前の値。`update` の右辺と同じ                                                                                   |
| `return gold'`                          | 手の後の値。この手が `gold` に代入しなければ、今の値                                                                |
| `return gold - 1`（型が `Nat`）         | エラー。変数への代入と違い、実行時に範囲を調べないので、`-> n: Int` と書く                                          |
| `guard` の `let`                        | `return` からも読める。`update` の `let` は読めない                                                                 |
| `when … or when …` のある操作の結果     | どの選択肢にも共通。`x'` は選ばれた選択肢の代入の値                                                                 |
| `return purchase.ok`                    | `includes purchase(…)` した操作の結果 `ok`（#404）。`update` の右辺でも読める。部品の操作なら `east.buy.bought`     |
| `transition 名前 on offer { bought … }` | その手の結果を名前で読む（#400）。`on` のない `transition`、ほかの操作の `transition`、`invariant` などでは読めない |
| `before(bought)`・`after(bought)`       | 書かない。結果はその手の値1つで、手の前後の値を持たない                                                             |

別の名前の操作や部品の操作を `includes` で包むときは、その結果を `操作.結果` で返せる（#404）。式を書き写さなくてよい。

```ideal
model Mall {
  enum Item = Bow | Sword
  var gold: one Nat
  var owned: set Item
  var refused: one Nat
  init { gold = 3, no owned, refused = 0 }

  behavior purchase(item: Item) -> ok: Bool {
    update { if { gold >= 2, item not in owned } then { gold = gold - 2, owned = owned + item } }
    return gold >= 2 and item not in owned
  }
  behavior buy(item: Item) includes purchase(item) -> bought: Bool {
    guard { refused < 3 }
    update { if { not purchase.ok } then { refused = refused + 1 } }
    return purchase.ok
  }
  transition PaidWhenBought on buy { bought iff after(gold) < gold }
  scope Int = 0..3
}
```

- 読めるのは、取り込む操作の `update` と `return`。`guard`・`when` の条件・`includes` の実引数では読めない。
- 結果の `x'` は、`return` で読むと手の後の値、`update` で読むと取り込んだ操作が代入した値になる。
- 同じ操作を2回取り込むと読めない。
- `when … or when …` のある操作では、共通の `update` と `return` は、引数の後の `includes` に書いた操作の結果だけを読める。選択肢が取り込む操作の結果は、その選択肢の `update` と `return` で読む。

選択肢ごとに違う値を返すときは、`includes` の後に `{ return 値 }` を書く（#409）。[売り場の例](../../fixtures/results/counter.ideal)

```text
behavior buy(item: Item) -> bought: Bool {
  when { item not in owned } includes pay(item) { return pay.ok }
  or when { gold < 3 } includes refuse(item) { return refuse.count > 1 }
}
```

- すべての選択肢に書き、本体の最後の `return` は書かない。
- `transition … on buy` の `bought` は、`buy_pay` の手なら `pay.ok`、`buy_refuse` の手なら `refuse.count > 1` の値になる。どちらの条件も成り立つ状態では、同じ引数の `buy` が両方の値を返しうる。

1つの選択肢だけが取り込む操作の結果を状態に残すときは、`return` の前に `update { … }` を書く（#413）。会計が断った回数を数える売り場は次のように書ける。[売り場の例](../../fixtures/results/refusals.ideal)

```text
behavior buy(item: Item) -> bought: Bool {
  guard { visits < 3 }
  when { item not in owned, refused < 2 } includes pay(item) {
    update { if { not pay.ok } then { refused = refused + 1 } }
    return pay.ok
  }
  or when { gold > 0 } includes look(item) { return true }
  update { visits = visits + 1 }
}
```

- `refused` を増やすのは `buy_pay` の手だけ。最後の `update` はどちらの手でも行う。
- `update` は一部の選択肢だけに書ける。`return` のない操作でも書ける。
- 同じ変数を、選択肢の `update` と最後の `update` の両方で代入するとエラー。右が `one` か `lone` の関係の行は、両方に書ける（`stock[a] = …` と `stock[b] = …`、#416）。
- 波かっこの中に `guard` は書けない。条件は `when` に書く。何も取り込まない選択肢も書けないので、その `update` を持つ操作を作って取り込む。

実装の側では、結果のある操作のメソッドが値を返す。Rust と MoonBit は `Option`（断ったら `None`）、Go は値と受理したかどうかの2つ、TypeScript の `apply` は断ったら `false`、受理したら `{ kind: "offer", result: true }` を返す。

## 既存の操作に条件と更新を足す

`behavior 名前(引数) includes 操作(実引数) { guard { … } update { … } }` は、取り込んだ操作のガードと更新に、自分のガードと更新を足した操作になる（TLA+ の `TraceRead == Read(h) /\ ti' = ti + 1`）。部品の操作は `includes fc.read(h)` と、インスタンス名を付けて書く。[1つのモデルの例](../../fixtures/includes/trace.ideal) · [部品の操作を取り込む例](../../fixtures/includes/composition/trace.ideal)

```ideal
model TraceCounter {
  enum Handler = A | B
  var reads: set Handler
  var count: one Nat
  var ti: one Nat
  init { no reads, count = 0, ti = 0 }

  behavior read(h: Handler) {
    guard { h not in reads }
    update {
      reads = reads + h
      count = count + 1
    }
  }

  // トレース: A、次に B
  behavior traceRead(h: Handler) includes read(h) {
    guard { ti = 0 implies h = A, ti = 1 implies h = B, ti < 2 }
    update { ti = ti + 1 }
  }

  reachable TraceDone { ti = 2 }
  invariant CountFollowsTrace { count = ti }
  scope Int = 0..3
}
```

| 書くもの                                  | 意味                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| ----------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `includes read(h)`                        | `read` のガードと自分のガードの両方が成り立つときに実行でき、両方の更新を同時に行う。同じ変数を両方が代入すると `assigned twice` のエラー。右が `one` か `lone` の関係の行 `count[from] = …`・`count[to] = …` は、両方の行を変える（#416）。`from = to` で値が違えば `Declarations` の違反なので、`guard { from != to }` と書く。`includes take(a), take(b)` で `a = b` なら、2回とも手の前の値から引くので1つしか減らない。[行を分けて書く例](../../fixtures/includes/rows/store.ideal)                                                                                                                                                                                                                                                 |
| `count'`（取り込む側の `update` の中）    | この手の後の `count`。取り込んだ操作が代入する変数だけに書ける。`update { ti = count' }`。取り込んだ操作と自分の `update` が別の行を変えるなら、どちらの行も新しい値で読む（#416）。`count` の行の右辺では読めない（自分の値から決まるため）。部品の状態は `m.phase'`。取り込んだ操作が代入しない変数に書くと `count' reads count after the step, but no included behavior assigns it` のエラー。印のない `count` は手の前の値のまま。何度も使うなら `update` の `let` で名前を付ける（`let left = from.(count')`、#417）。`guard`・`when`・実引数では読めない。`update` の中で `after(count)` は書けない。[同じ手で記録する例](../../fixtures/includes/primed/root.ideal) · [`let` で読む例](../../fixtures/includes/primed/left.ideal) |
| `includes read(h), switch(m)`             | 複数の操作を取り込める。書いた順にガードと更新を並べる。取り込んだ操作がさらに `includes` を持ってもよい（自分自身を取り込むと `includes itself`）                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 実引数                                    | 仮引数の型の値1つになる式。自分の引数（`read(h)`）、`enum` のメンバー（`read(A)`）、状態から読む式（`read(at(trace, ti).handler)`）、ほかのインスタンスの `derive`（`includes w.tick(env.reading(true))`）。手の前の状態で評価する。空でありうる式はエラー。範囲の sort の引数には、`derive` と同じく、範囲に入ると分かる整数も渡せる（#438）。`includes has(), read(held)` のように、先に並べた操作のガードが示すことは使える（#412）。取り込んだガードは自分の `guard` より先に評価されるので、`some at(trace, ti)` は自分の `guard` ではなく `when { some at(trace, ti) } includes read(at(trace, ti).handler)` の条件に置く                                                                                                          |
| 取り込まれた操作                          | 単独の操作ではなくなる。`fairness`・`transition 名前 on read`・`idealis-check branches model read` で名前を使うとエラー。`read` と同じ手を単独でも残すには、別名の `behavior again(h: Handler) includes read(h) {}` を足す                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `includes fc.read(h)`（構成のモデルの中） | 部品の操作 `fc_read` を取り込む。取り込んだ更新は部品の状態を書いてよいが、自分の `update` からは書けない（`cannot write`）。`export behavior read` は公開の対象から外れる                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |

`idealis-check deadlock model.ideal --unless TraceDone` は、取り込んだガードがトレースの次の手を拒んで止まる状態を返す（TLA+ のトレース検証での deadlock）。モデルに `deadlock TraceStuck unless { ti = 2 }` と書けば、構成ごとに同じ問いを検査する（下の「停止の性質」）。

`instance` に `steps` を付けると、部品の操作のうち単独の手として残すものを選べる。TLA+ のトレース仕様の `Next` にトレースの操作だけを並べるときは `steps none` にする。[部品の操作を単独の手にしない例](../../fixtures/includes/steps/trace.ideal)

| 書くもの                                   | 意味                                                                                                                                                                                               |
| ------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `instance fc = Log`                        | 部品の操作はすべて単独の手になる（`includes` で取り込んだものを除く）                                                                                                                              |
| `instance fc = Log steps none`             | 部品の操作はどれも単独の手にならず、`includes fc.read(h)` を通してだけ実行される。取り込まれた操作と同じく、`fairness`・`transition … on`・`branches` で名前を使うとエラーで、公開の対象から外れる |
| `instance fc = Log steps atomicStep, read` | 並べた操作だけを単独の手に残す。未知の名前、同じ名前の重複、`none` と名前の併記はエラー                                                                                                            |

### 条件ごとに取り込む操作を選ぶ

`guard` と `update` の間に `when { 条件 } includes 操作(実引数)` を `or` でつないで並べると、1つの `behavior` が条件ごとに別の操作を取り込む（TLA+ の `G /\ ((c1 /\ Read(h)) \/ (c2 /\ Decide(h))) /\ ti' = ti + 1`）。`guard` と `update` はどの選択肢にも共通。[トレースの例](../../fixtures/includes/alternatives/trace.ideal) · [モードで選ぶ例](../../fixtures/includes/alternatives/dispatch.ideal)

```text
behavior traceStep() {
  guard { some at(trace, ti) }
  when { at(trace, ti).kind = Read } includes read(at(trace, ti).handler)
  or when { at(trace, ti).kind = Decide } includes decide(at(trace, ti).handler)
  update { ti = ti + 1 }
}
```

| 書くもの                                            | 意味                                                                                                                                                                                                                                                                                                                                                     |
| --------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `when { c } includes a(…), b(…)`                    | 選択肢1つ。共通の `guard`、条件 `c`、取り込んだ操作のガードがすべて成り立つときに実行でき、取り込んだ更新と共通の `update` を同時に行う。選択肢が1つなら `behavior` の名前のまま1つの操作                                                                                                                                                                |
| 検査済みモデル                                      | 選択肢ごとに1つの操作 `traceStep_read`、`traceStep_decide` になる（名前は `behavior` の名前と取り込んだ操作の名前。同じ操作を取り込む選択肢は `t_read_1`、`t_read_2` と番号を付ける。インスタンス `fc` の中の `flip` の選択肢は `fc_flip_fc_flipX`）。反例や `deadlock` の手にはこの名前が出る                                                           |
| `when { c } includes pay(i) { return pay.ok }`      | その選択肢の手が返す値（#409）。値の書き方は本体の最後の `return` と同じで、引数の後の `includes` とその選択肢が取り込んだ操作の結果を読める。`-> 名前: 型` の宣言は1つ。書くならすべての選択肢に書き、本体の最後の `return` は書かない。[売り場の例](../../fixtures/results/counter.ideal)                                                              |
| `when { c } includes pay(i) { update { … } }`       | その選択肢の手だけが行う代入（#413）。`return` があればその前に書く。取り込んだ更新、共通の `update` と同時に行い、共通の `update` と同じ変数に代入するとエラー（右が `one` か `lone` の関係の行は両方に書ける、#416）。読めるのは選択肢の `return` と同じ結果で、`x'` は取り込んだ操作が代入した値。[売り場の例](../../fixtures/results/refusals.ideal) |
| `when { some held } includes a(held)` の後の `held` | 共通の `update`・`return` と `transition … on` でも値1つと読む（#412）。選択肢が2つ以上なら、どの選択肢も `some held` を条件に書くか、`guard { some held }` を持つ操作を取り込んでいるときだけ。1つの選択肢だけの条件は、その選択肢の `update` と `return` で使える                                                                                      |
| `fairness weak traceStep`                           | 選択肢の和の公平性 `weak (traceStep_read \| traceStep_decide)`。引数ごとの `weak traceStep(*)` はエラー                                                                                                                                                                                                                                                  |
| `transition 名前 on traceStep { … }`                | どの選択肢の手でも成り立つことを検査する                                                                                                                                                                                                                                                                                                                 |
| 選択肢を持つ操作を `includes` する                  | 選択肢が2つ以上ならエラー。選択肢の操作を直接取り込む。`witness-step`・`branches` などにも選択肢の操作の名前を渡す                                                                                                                                                                                                                                       |

### ガードの先頭で式に名前を付ける

`guard` の先頭に `let 名前 = 式` を置くと、手の前の状態の式に名前が付き、ガードの残り、すべての `when` の条件とその `includes` の実引数、`update` から読める（TLA+ の `LET e == trace[ti] IN …`）。型検査で式に置き換えるので、検査済みモデルと IR は手で置き換えたモデルと同じ。[トレースの例](../../fixtures/guard-let/trace.ideal)

```text
behavior traceStep() {
  guard {
    let e = at(trace, ti - 1)
    some e
  }
  when { e.kind = Read } includes read(e.handler)
  or when { e.kind = Decide } includes decide(e.handler)
  update { ti = ti + 1 }
}
```

| 書くもの                                            | 意味                                                                                                                                                                                                                                                               |
| --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `let e = at(trace, ti - 1)` の後の `some e`         | 値が最大1つで空でありうる束縛は、`some e` の後で値1つになる。`let e = reads` のように複数の値をとりうる束縛は、`some e` の後も値1つにならない。`some e` がなければ `e.handler` を実引数にすると `needs one value` のエラー。`when { some e }` の条件に置いてもよい |
| `includes read(e.handler)`（引数の後）              | エラー。引数の後の `includes` は自分の `guard` より前に検査するので、ガードの束縛を読めない（`reads e, a binding of t's guard`）。`when { … } includes read(…)` に移す                                                                                             |
| 状態・引数・`derive` と同じ名前、先の束縛と同じ名前 | `shadows another name` のエラー。ガード、`when` の条件、選択肢の実引数、`update` の中の量化 `all e: …` で束縛を隠す場合も同じ。引数の後の `includes` の実引数は束縛を読めないので、その中の量化は同じ名前を束縛できる                                              |
| `update` の `let` と同じ名前                        | `update binding e shadows a binding of t's guard` のエラー。`update` の `let` はガードの束縛を読める                                                                                                                                                               |
| 取り込んだ操作が同じ名前を量化で束縛する            | `read binds e, a binding of t's guard` のエラー                                                                                                                                                                                                                    |
| 条件の後の `let`                                    | 構文エラー。`let` は条件より前に、1行に1つ書く                                                                                                                                                                                                                     |
| `when { let … }`                                    | 構文エラー（`a when condition cannot bind names; put let bindings at the start of guard`）。`when` の条件で名前は付けられない                                                                                                                                      |
| エラーの位置                                        | 束縛の式のエラーはその `let` の行（式の中の項のエラーはその項）を指す（`update` の `let` も同じ）。束縛を展開したガードの条件が大きすぎるエラーはその条件、`when` の条件ならその `when` の行を指す                                                                 |

## 時間を待つ状態機械

分や時間の単位で待つ状態機械は、性質が読む待ち時間の順序（`retryAfter < giveUpAfter < cap`）だけを残して小さい整数にする。[待ちの部品と単独の根](../../fixtures/composition/timed-wait/wait.ideal) · [環境を部品に分けた合成](../../fixtures/composition/timed-wait/watch.ideal) · [握手のカウンタ](../../fixtures/composition/timed-wait/handshake.ideal) · [判定と `conform` の試験](../idealis-check/tests/timed_wait.rs)

| 書くもの                                                 | 意味                                                                                                                                                                                                                                                                                                             |
| -------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `derive sat(x: Int) = if { x < cap } then x else cap`    | 経過時間を `cap` で飽和させ、`scope Int` の中に収める（`elapsed = sat(elapsed + 1)`）                                                                                                                                                                                                                            |
| `fact { retryAfter < cap, giveUpAfter < cap }`           | 比較するどの値よりも `cap` を大きく保つ。この `fact` がないと、`cap = 3`・`giveUpAfter = 4` の構成では経過時間が 4 に届かないので待ちは諦めず、`GivesUp` が `unreachable` になり、ほかの問いは成り立ったままになる。`fact` があればその構成は `empty` になり、通常の実行が失敗する                               |
| 順序を変えるごとの `config`                              | 実際より短い待ちを別の構成にし、破れる性質を `expect` に書く。`giveUpAfter` を `retryAfter` と同じにした `giveUpFirst` では、`GivesUpOnlyAfterRetrying` が深さ 2 で `violated`                                                                                                                                   |
| `export model Wait { … }` の後の `model WaitAlone { … }` | 一つのファイルが部品にも、単独で検査できるモデルにもなる。根が自分の状態を持たなければ、`WaitAlone` への `conform` は部品の状態（`w_phase`・`w_elapsed`・`w_retried`）だけを実装と比べる。構成の `rel` は状態に入らない                                                                                          |
| `export behavior tick(r: Reading)`                       | 部品の入力を、ポートで環境の状態を読む代わりに操作の引数にする。命令が実装の入口（時刻と入力を受け取る関数）に対応する。合成のモデルは `includes w.tick(env.reading(true))` で環境から引数を作る                                                                                                                 |
| `rel lag: one Nat` と `guard { lost < lag }`             | 環境の故障や遅延に上限を付け、上限だけが違う構成で性質が破れ始める点を見る。上限がないと、遅延が終わらない経路で性質が破れ、設計がどの仮定に頼るかがわからない。読み取りを3回まで失う `fewLosses` では `GivesUpOnlyWithoutSignal` が成り立ち、諦めるまでの待ちと同じ4回まで失う `manyLosses` では深さ 4 で破れる |

実装との照合で時刻をどう対応させるかは [idealis-check の README](../idealis-check/README.md#conform-a-timed-state-machine) に書く。

### 飽和するカウンタを握手に使う

送り手が要求の数を 3 で飽和させて数え、受け手が受け取った数を記録して、二つが違う間を保留中とする。受け手が 3 を受け取った後の要求は数を変えないので、保留中にならずに消える（`saturating` の `OwedIsPending` が深さ 7 で `violated`）。#317 では、こうして要求が消えたため、部品に分けたモデルが故障のない構成で、分ける前のモデルの至らない停止状態に至った。飽和した後は 2 と 3 を交互にとり、保留中を `taken != sent` とすれば、新しい要求は必ず数を変える（`alternating` では成り立つ）。交互にとる数は2回変えると受け取った数に戻るので、保留中に来た要求は数を変えずに保留中の要求に合流させる（合流させないと `alternating` でも深さ 5 で破れる）。

## 実行と構文の変更

上のモデルを一つずつ `.ideal` に保存して検査できる。リポジトリのルートで、発送例の違反を見るには次を実行する。

```sh
cargo run --quiet --locked --manifest-path crates/idealis-check/Cargo.toml \
  -- shipment.ideal --checker reference --question KeepsTracking
```

`just idealis-model-test` はこのページからモデルを読み、参照評価器の判定・最短深さと TLA+ による公平性の有無の差を検査する。構文を変えるときは、先に書きたい例と互換性の条件を記録し、同じ変更で必要な例と期待値を更新する。[文法の意思決定ログ](grammar-decisions.md) · [検査コード](tests/cheatsheet.rs)

[ブラウザ・Node.js・オブジェクトストアの接続パターン](../../examples/model-patterns/README.md)では、同じモデルを実行して環境の観測と照合する。

[修正・不足機能・候補の台帳](backlog.md)

## 一つの操作内で更新値を選ぶ

条件付き更新で意図して到達不能にしている腕は、`then expect unreachable "理由" { ... }` または `else expect unreachable "理由" { ... }` と書く。`idealis-check coverage` で期待を確認でき、腕に到達したら操作列付きの `expectation_mismatch` になる。[受領記録の例](../../examples/model-patterns/crash-recovery/receipt-wire.ideal)

代入の右辺に直接書く `if` では、腕の値の前に置く。`else expect unreachable "閉鎖後の版のみ復旧する" false` のように書ける。[チェックポイントの復旧](../../examples/model-patterns/crash-recovery/receipt-checkpoint.ideal)

`update` の先頭で `let nextRevision = revision + 1` と書くと、更新前の状態から得る同じ式を後続の束縛や複数の代入から参照できる。束縛はその `update` の中で使える。[編集の再送](../../examples/model-patterns/offline-merge/retry.ideal)

`let` は代入より前に、1行に1つ書く（代入の後に書くと構文エラー）。条件（`some b.loans` など）を束縛すると Bool 値になる（`bool { some b.loans }` と同じ）。束縛した値は後の `let`、代入、値の `if` の条件から読める。代入の右辺はすべて操作前の値を読むので、更新後の値で分岐したいときは、その値を `let` で求めて条件に使う。取り込んだ操作が更新する値なら、`let left = from.(count')` と `x'` で読める（#417）。

```text
update {
  let held = b.loans
  let next = attempts + 1
  attempts = next
  phase = if { next = 3 } then Failed else Trying
  loans = if { some held } then loans else loans + b -> m
}
```

`shown = if { request = latest } then request else shown` は、完了した要求が最新のときだけ表示を替える。条件と選ばれた値は操作前の状態から読む。同じ操作で `pending` を更新しても、条件の読み取りには影響しない。[検索のモデル](../../examples/model-patterns/latest-request/search.ideal)

`append(take(history, cursor + 1), destination)` は現在のエントリまでを残し、次の画面を追加する。`take` の件数が0以下なら空列、長さ以上なら元の列を返す。[認証付き画面履歴のモデル](../../examples/model-patterns/auth-history/history.ideal)

`loaded = loaded ++ tab -> version` は、そのタブの行を読み込んだ版で置き換える。右辺に現れないタブの行は維持する。右辺に同じキーの値が複数あればすべて残り、多重度は代入先で検査する。[2タブの同時編集](../../examples/model-patterns/tab-settings/settings.ideal)

`elements(pending) = outcome.Waiting` は、待機列の値と「待機中」の値が同じ集合であることを表す。重複や順序を調べるときは列を比較する。[ストリームの終端](../../examples/model-patterns/stream-terminal/stream.ideal)

`removeAll(waiting, item)` はその値をすべて取り除き、残りの順序と重複を保つ。右辺には除外する値の集合を渡せる。[待機書き込みの取り消し](../../examples/model-patterns/backpressure/channel.ideal)

列の先頭を末尾へ移す式は `append(tail(pending), at(pending, 0))`。`some at(pending, 0)` をガードに置くと、`append` に渡す値が1つあることを型検査でも示せる。`at` は範囲外なら値を返さない。保存結果が列の最大長を超えると `Scope` に違反する。[再試行待ちのキュー](../../examples/model-patterns/crash-recovery/rotate-queue.ideal)

`Checkpoint { pending: saved.pending, retries: saved.retries - 1 }` は、保存済みのキューを保って再試行回数を1つ減らす。回数を `Nat` へ書き込む場合は、`saved.retries > 0` をガードに置く。復旧前の `restored` は `lone` なので、`some restored implies ...` で値があるときにフィールドを検査できる。[再起動と試行回数](../../examples/model-patterns/crash-recovery/restart-budget.ideal)

履歴を列のまま保持し、`batch in elements(applied)` でバッチ全体が適用済みか調べられる。`#elements(applied) = len(applied)` は、同じバッチが列に重複していないことを表す。[適用済みバッチの記録](../../examples/model-patterns/crash-recovery/deduplicate-batch.ideal)
