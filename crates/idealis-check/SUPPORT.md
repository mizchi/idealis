# idealis-check の対応チェックリスト

チェック済みは、Idealis のモデルの問いを、登録した検査器が宣言した範囲で答え、用語集の語で返す範囲。未チェックは未対応または対象外で、実装予定を約束しない。

## 対応済み

- [x] `mutate` はモデルの操作と初期状態を1か所ずつ変えた変異体（ガードの削除・否定・比較の反転、更新の削除、操作の削除、初期条件の削除・比較の反転）を作り、モデル自身の性質で判定する。性質の `expect`（なければ種類の既定）と違う確定の答えが出れば `killed`、すべて期待どおりなら `survived`、確定の答えがなければ `unknown`、型検査を通らなければ `invalid`。得点は killed /（killed + survived）。モデル自身が性質を満たさなければ変異体を流さず `baseline-failed`（終了コード 2）、モデル自身の性質に確定の答えが出なければ（予算切れ・検査器の失敗）`baseline-unknown`（終了コード 3、#371）、存在しない検査器の名前は検査の前に終了コード 2、`--min-score` を下回れば終了コード 1。性質は変えない。比較の反転、変異体が元と異なること・性質以外を変えないこと・id の一意性・個数、判定と得点の性質を Lean で証明した（Rust からの転記に対する証明で、例題モデルでの対応は回帰試験で確かめる）。回帰試験は CLI と同じ読み込みで `examples/` のモデルをすべて読み、読めないファイルは仕様・部品・同じディレクトリの構成が import する断片に限る。id の一意性のため、検証は宣言の名前 `init` を拒否する（JSON IR も、#372）。`mutate::conform` は同じドライバで元のモデルと各変異体に `conform`（観測を渡せば `conform_observed`）を流し、`mismatch`・`invalid` を killed、`matched` を survived、`bounded`・`unknown`・`empty`・`error` を unknown にする。元のモデルが一致しなければ変異体を流さない。`--list` は判定せずに id だけを出す（#316、[照合での試験](tests/mutate_conform.rs)）。比較は式の中（`if` の条件・`select` の述語・量化子の範囲）も前順序で数えて反転する。`=`・`in` 1つ（`not` の下も可）だけのガードは反転がガードの否定と同じなので `.0` を作らない。引数の範囲 `d: S` が加えるガード `d in S` は変異させない（#370）。[回帰試験](tests/mutate.rs) · [Lean の証明](../../formal/mutate/Mutate.lean)
- [x] `spec-compile` は `.ideal` の仕様を既存 JSON に変換する。仕様がモデルを参照し、構成は仕様を参照しない（#326）。`traceability` と `impact` は仕様ソースを直接読める。[microblog の仕様](../../examples/model-patterns/worker-microblog/model.spec.ideal)
- [x] `localization.required` で名前・定義・規則の本文と、記述されたモデルの説明に必要な翻訳を検査する。`localization.fallback` は Studio に表示順を渡す。[検査の例](tests/localization.rs)

- [x] `--checker rprob` と `--checker all` で有限の安全性・到達性・時相を検査する。対応外の理由は `capabilities` と共有し、時相の違反では再生済みの循環を返す。[登録と CLI の試験](tests/capabilities.rs)
- [x] 言語の核と SAT の拡張を [`docs/language-core.md`](../../docs/language-core.md) に定める。`examples/` と `fixtures/` のすべてのモデル（構成ごと）で、各検査器の拒否が文書の表のどれかに当たること、表のどの行も実際の拒否に当たることを確かめる（#323）。範囲のない sig を持つモデル（構成を選ぶ前の素のモデル）は、どの検査器も panic せず `no scope for X` で拒否する。[回帰試験](tests/language_core.rs)

- [x] IR の `sig_members`（sig ごとの名前付きの個体の並び）を読み書きし、往復しても IR と判定は変わらない。名前付きの個体を持つ sig を取り込んだ部品と根のモデルの構成を4つの検査器で検査する。witness と `validate` は個体を名前で出し入れする。`export model` の中の型は `export sig` を案内するエラー（#276）。[回帰試験](tests/named_members.rs)
- [x] 問い: モデルの`invariant`・`reachable`と、組み込みの`Declarations`（0101）。
- [x] `.ideal` の構成（`import`、`export model`、`port read|write`、`instance`、`connect`、`guarantee`・`assume`・`exercise`、`localization`）を結合と検査に写す。エラーは部品のファイルの位置を指す（0164）。構成に `specification =`・`dictionary =` を書くと、仕様の側から参照して `--spec` で渡すよう案内するエラーにする（#326）。[構成の試験](tests/composition.rs)
- [x] 構成の `explain` は部品のファイルの元の行と、構成での名前（`east.commit`、`east.head`）を示す。部品の量化と `let` の変数が構成の名前と同じなら接頭辞を付けて衝突を避け（`.` の右の使用も含む）、同じ名前の引数も内部では空いている名前に置き換え（有効範囲と `transition … on` の本体だけ、型と量化の範囲は残す）、束縛と有効範囲と使用の位置は構文の層の解析器が返すものを使い（`examples/` と `fixtures/` の単独で読めるモデルと構成で検査）、`explain` は操作の `guard` の行を解析器の位置で指し、`guard` のない操作は宣言の行を指す。`explain`・反例・`witness`・`validate`・生成する束縛・IR の `written` には書いた名前を示し、`connect` の未知の状態はその行を指す。`instance` は構成のファイルが宣言または `import` したモデルだけを指し、別のファイルの同じ名前のモデルは衝突しない。`data N = Sort` は後ろの括弧からフィールドを読まない（#227）。[構成の試験](tests/composition.rs) · [束縛の全数の試験](tests/binder_corpus.rs)
- [x] 構成の根の操作が `includes fc.read(h)` で部品の操作を取り込める。取り込んだ更新は部品の状態を書け、取り込む側の `update` は従来どおり部品の状態を書けない。取り込まれた `export behavior` は公開の対象から外す。トレースを再生できる場合と取り込んだガードが止める場合の判定・`deadlock` の出力が、手で書き下したモデルと一致する（#247）。[回帰試験](tests/includes.rs)
- [x] `instance fc = Model steps none` と `steps a, b` で、部品の操作のうち単独の手に残すものを選べる。外した操作は `includes` を通してだけ実行され、`fairness`・`transition … on`・`branches` で使うとエラー、公開の対象からも外れる。部品にない名前、重複、`none` と名前の併記はエラー。参照評価器・explicit・rprob の判定、`deadlock --unless TraceDone` の初期状態の deadlock、IR が、その操作を持たない手書きのモデルと一致する（#270）。[回帰試験](tests/instance_steps.rs)
- [x] `includes` の式の実引数と `when … includes` の選択肢を持つモデルが、手で分けたモデルと参照評価器・explicit・rprob で同じ判定・網羅・深さを返す。`fairness` の名前は選択肢の和の公平性、`transition … on` は各選択肢の手を検査し、`deadlock` の手に選択肢の操作の名前が出る。JSON IR は複数の操作の `transition` を `actions` に持ち、往復しても判定は変わらない。`export` した選択肢を持つ操作は選択肢の操作として公開する。部品の中の選択肢も手で分けたモデルと同じ判定を返す。`steps none` のインスタンスの操作を選択肢で取り込むトレースも同じ。複数の操作の `transition` の IR は、操作の重複と引数の違いを読み込みで拒む。`witness-step`・`branches`・`dead-code --instances` に選択肢を持つ操作の名前を渡すと選択肢の操作の名前を示し、構成のエラー文は部品の操作を `fc.read` と書く（#275）。[回帰試験](tests/includes.rs)
- [x] `guard` の先頭の `let` を持つモデルが、束縛を手で置き換えたモデルと参照評価器・explicit・rprob で同じ判定・網羅・深さ、同じ `deadlock` の出力と IR を返す。トレースを再生できる場合と取り込んだガードが止める場合、1つのモデルと `steps none` のインスタンスの部品の操作で確かめた。束縛の値の `if` は手で置き換えた `update` の `if` と同じ `branches` の結果になり、`binding` に束縛の名前が出る（#282）。[回帰試験](tests/guard_let.rs)
- [x] 引数の型に集合の式を書いたモデル（#321）が、型全体の引数とガードで書いたモデルと4つの検査器で同じ判定・網羅・深さ・`unsupported` の理由を返す。`dead-code --instances` と `pbt-cases` は集合の要素だけを並べ、IR は引数の `domain` とガードの両方を持ち、ガードのない IR にはガードを加えて読む。`scope Int` の外に出うる集合は参照評価器・explicit・rprob が対応外と答える。[回帰試験](tests/set_domain.rs)
- [x] JSON の構成（`.project.json`・`.rmodel.json`・`.component.json`）と `component` コマンドを誤りにし、置き換え先を示す（#326）。examples の JSON は `.ideal` の構成に置き換えた。[誤りの試験](tests/upgrade.rs)
- [x] `outline` で構成が読むファイル、インスタンスごとのファイルと接続したポートを出す。Studio が構成を読むのに使う。
- [x] 通常の実行は、性質の `expect`（なければ既定の期待）に反する確定した判定で終了コード1を返す。`unknown` と `bounded` は失敗にしない（0164）。[期待の試験](tests/expectations.rs)
- [x] `config` のあるモデルは、通常の実行ですべての構成を検査し、JSON の問いに `config` を付ける。構成ごとの期待に反すれば終了コード1。`--config NAME` で一つを選ぶ。`capabilities`・`witness`・`witness-step`・`dead-code`・`generate`（`ir` は構成を下ろしたモデル、`rust` の `conformance()` は選んだ構成を検査し、`conformance_in` は型を共有する構成を検査）・`validate`・`observation-pair`・`refines`（詳細モデルの構成。抽象モデルは `--abstract-config`）は `--config` を取る。`generate` の `--public`・`branch-map`・`source-view`・`dictionary` は `--config` を取らず、構成のあるモデルを拒否する。ほかのコマンドは構成のあるモデルを拒否する。構成のモデルの読み取りポートは固定する `rel` にもつなげる（0166）。[構成の試験](tests/configs.rs)
- [x] 構成のあるモデルの生成した Rust は、選んだ構成と sig の個体が同じ構成をすべて `CONFIGS` に挙げ、`conformance_in(構成, budget)` でどれでも照合する。`conformance()` は `--config` の構成を照合する。構成の `rel` の値だけ違う再現モデルで、構成の値を読む実装は両方の構成に一致し、上限を固定した実装は片方だけに不一致になる。`CONFIGS` にない構成は照合せずに `error`。`scope Handler` の大きさが違う構成は `CONFIGS` から外す。`--config` なしの生成はすべての構成の型が同じときだけ受け付け、`conformance()` を出さない（#315）。`CONFIGS` を出す束縛では、`CONFIGS`・`conformance_in` という名前の sig の型は `__idealis_` を付けた名前にし、個体の名前は変えない。その束縛はコンパイルでき、両方の構成に一致する。`CONFIGS` を出さない束縛では sort の名前のまま。[回帰試験](tests/generated_configs.rs) · [生成した束縛](tests/generated/limit.rs) · [名前を変えた束縛](tests/generated/reserved_names.rs)
- [x] 時間を待つ状態機械の例（#317）: `fixtures/composition/timed-wait` の待ちの部品と単独の根、環境を部品に分けた合成、握手のカウンタは、参照評価器・explicit・rprob で同じ判定と深さを返し、SAT（#322）は手数の上限の中で見つけた経路に同じ判定と深さを返して、より深い経路は見逃しうる（`bounded`）。各構成の `expect` どおりで通常の実行は終了コード 0。`fact` を外すと `cap` が待ち時間より小さい構成で待ちが諦めなくなり、`fact` があればその構成は `empty`。`WaitAlone` への `conform` は、待ちをミリ秒で持つ実装に両方の構成で `matched`、1 単位遅れて諦める実装に `mismatch`。[回帰試験](tests/timed_wait.rs) · [文書](../idealis-model/CHEATSHEET.md#時間を待つ状態機械)
- [x] 生成した Rust の束縛は、生成する項目・import・prelude の型・局所変数と同じ名前の sort があってもコンパイルできる（#342）。`Driver`・モデルの trait・`Value`・`Option`・`String`・`MODEL`・`x` という名前の sort の型は `__idealis_` を付けた名前になり、衝突しない `I`・`conformance`（enum）・`Result` は名前のまま。その束縛の正しい実装は一致し、引数を無視する実装は不一致になる。`State`・`Config`・`Command` という名前の sort の束縛もコンパイルでき、JSON を読み書きできる。JSON Schema がその sort を `__idealis_` を付けた鍵で定義するので（#345）、正しい実装は一致し、大きさを無視する実装は不一致になる。`validate` もその名前の sig の個体を受け付け、sig の外の個体は拒否する。[回帰試験](tests/generated_names.rs) · [スキーマの試験](tests/schema_names.rs) · [生成した束縛](tests/generated/colliding_names.rs) · [状態の名前の束縛](tests/generated/state_names.rs)
- [x] `config` の `checks` が選ばない性質は、検査せずに各検査器の答えを `skipped`（`detail` は `not selected by config NAME`、`coverage` は `none`）にする。`skipped` は確定した判定・合格・失敗・食い違いのどれにも数えない。`--question X` で X を選ばない構成は `skipped` を返し、すべての答えが `skipped` の実行は終了コード3（`nothing was checked`）。答えられない検査器は `unsupported` に残り、一つも答えられなければ `checks` のないモデルと同じ終了コード2。IR は `selection` に選択を保持し、往復しても答えは変わらない。`capabilities` と `witness` は `skipped` を示し、`checker-request` と `checker-verify` は選ばない問いを拒否する。`validate` は選ばない不変条件で制約しない。検査器の対応と探索は選ぶ性質と問いだけのモデルで決め、選ばない性質が選んだ性質を `unsupported` にしない。選んだ性質の答えは `checks` のないモデルと一致する（#283）。[回帰試験](tests/config_checks.rs)
- [x] `const` を固定しない構成のあるモデルは、`--config` でどの構成を選んでも読み込みで終了コード2になる。固定した `const` は、同じ値を固定した `rel` と4つの検査器で同じ答えを返す。部品の `const` はインスタンスの名前空間に移り、エラー文は `east.cap` と書く。IR は関係の任意フィールド `const` を読み書きし、`fact` の固定がなければ拒否し、フィールドのない以前の IR は `rel` として読む。`witness` と `pbt-cases` は固定した値を示す。`fact` のメンバーごとの固定と、固定済みの `const` を読む固定は、同じ値をリテラルで固定したモデルと `--checker all` で同じ答えを返す（#319）。[回帰試験](tests/constants.rs)
- [x] `unchecked` の性質は `checks` が挙げる構成だけで検査し、構成のない実行・`checks` のない構成・挙げない構成では `skipped`（`detail` は `unchecked, and no config's checks names it` か `not selected by config NAME`）にして `expect` を使わない。選ぶ構成なしの `--question` は `skipped` で、すべてが `skipped` なら終了コード3。IR は任意の `unchecked` を持ち、存在しない性質と重複を拒否し、`unchecked` のない IR はすべての性質を検査する。Alloy・TLA+ の下ろし、`capabilities`・`witness` は検査しない性質を外し、rprob が下ろせない `unchecked` の性質があっても検査する性質を rprob が答える。部品の性質は `checks { inst.Name }` で選び、部品の中で `export unchecked` と書ける。`coverage`・`branches`・`dead-code`・`deadlock`・`explain` は検査しない性質（#283 の選ばない性質を含む）を評価しない。`--question` のない実行では、選んだ検査器が答えられない検査しない性質は答えのない報告になり、終了コードを決めない（#304）。[回帰試験](tests/unchecked.rs)
- [x] `upgrade`（旧名 `upgrade-header`）は、文法を確定する前の形を今の形にして出力する。波括弧が必須になる前の `model 名前`（次の根の `model` かファイルの終わりまで）を `model 名前 { … }` に、`sig X` を `entity X` に、`record X { … }` を同じ幅の `data X = { … }` にする（#326）。解析器は `sig` と `record` を、`upgrade` を案内する構文エラーにする。コメントと文字列の中は変えない。既定では行と列を変えず、`--indent` は宣言を2文字字下げする。波括弧のあるモデルはそのまま。`evals/` に残る以前の入力は、これを通してから検査器に渡す（採点スクリプトはまだ通していない）。部品の組み立て・JSON のプロジェクト・部品の記述子は、根のモデルの閉じ括弧を連結したテキストの末尾に移し、ほかの断片を波括弧の中に入れる。[変換の試験](tests/upgrade.rs)
- [x] `fmt [--check] FILE… | -` は、括弧の深さから行の字下げ（1段2文字）を決めて書き換える。式の続きの行は、書いた人が文の最初の行より深く下げていれば、その差を保つ。`derive` の `let` と値の行も同じ（#393）。`"""` の中の行は変えず、行末の空白を除く。整形の前後で字句の列が変わる場合は書き換えずに失敗する。`--check` は書き換えるファイルを表示して 1 で終わる。`-` は標準入力を整形して標準出力に書く。`just ideal-fmt-check` が repo の `.ideal`・`.model`（`evals/`・archive・vendor を除く）を検査する。[整形の試験](tests/format.rs)
- [x] 一つのファイルに複数の `model` を書ける。最初の `model` より前の型と `import` は共有し、各モデルの宣言はそのモデルだけが読む。通常の実行はすべてのモデル（構成があれば各構成）を検査し、モデルが複数あれば JSON の問いに `model` を付ける。期待に反すれば終了コード1。`--model NAME` で一つを選ぶ。モデルが複数あるファイルでは `--config`・`--question` とモデルを読むほかのコマンドが `--model` を要求し、モデルを読まないコマンドは `--model` を拒否する。モデルが一つのファイルの出力は変えない。位置は元のファイルの行と列で報告する（#248）。[複数モデルの試験](tests/models.rs)
- [x] `import { 名前 } from` は取り込むファイルの最初の根の `model` より前（型と `export model` の部品）だけを読む。名前を挙げない `import "path"` は従来どおりファイル全体を断片として加える。根のモデルを持つファイルも、単独で検査できるまま部品を取り込める（TLA+ の cfg を持つモジュールを `EXTENDS` するのと同じ）。根のモデルの中だけで宣言した名前は公開されず、取り込むと `does not export`（#261）。[複数モデルの試験](tests/models.rs)
- [x] 検査器の宣言（`supports`）: 参照評価器は関係の取りうるtupleが20以下ならcomplete、明示状態（rtlc）はcomplete、SAT（ralloy）はstepsまでのbounded（0101）。
- [x] 検査器が失敗した `error` の答えは、宣言した網羅によらず `coverage` を `none` にする。参照評価器・explicit の評価エラーと下ろしの失敗、SAT の資源の上限、アダプタが返した `error`、メタデータで退けた答えのどれも `complete` や `bounded` を名乗らない（#330）。[回帰試験](tests/error_coverage.rs)
- [x] 深さの上限（#246）: 参照評価器・明示状態・rprob は、完全な探索が `unknown` に終わったとき、モデルの `scope steps = N` を上限に答え直す。初期状態から N 回までの遷移で至る状態がすべて整数の範囲と宣言を守り、予算内に調べきれたときだけ `holds`・`unreachable` を `bounded`（`steps: N`）で返す。完全な探索で決まる答えと N より深い反例は変えない。時相の問いには有界の答えを出さない。[回帰試験](tests/depth_bound.rs)
- [x] 明示状態の状態数の予算（`--max-states`）は探索を止める。`receipt-frontier.ideal` の `RemovedReceiptsAreFenced`（1,940 状態）は、work 50,000,000 のもとで状態数 10・100・1,000 なら予算 `states` の `unknown`、5,000 なら `complete` の `holds`。#287 の前の下ろしは閉包の各段が前の段を要素ごとに読み、状態数 10 でも work の予算を使い切っていた（#293）。work を状態数より先に使い切る問いは予算 `work` の `unknown` のまま。[回帰試験](tests/state_budget.rs)
- [x] SAT の到達性検査は、到達条件を満たす経路がないとき、同じ経路長と残予算で初期状態の有無を確認する。`empty`、`unreachable`、予算切れの `unknown` を区別する。[検査器間の回帰試験](tests/registry.rs)
- [x] SAT の `violated`・`reachable` は、Alloy の反例で性質が初めて破れる（満たされる）状態までの遷移の数を `depth` に、そこまでの操作と引数を `trace`（`witness` と同じ `config`・`initial`・`commands`・`finalState`）に付ける。各手の操作と引数は、参照評価器の手のうち次の状態が一致するものから選び、変化のない手は除く。読み戻せない手があれば `trace.undecoded` にその手を書き、空の経路にしない。反例は最短とは限らないので、深さは `steps` 以下で、完全な探索の最短の深さ以上。合成のモデルの操作名は他の検査器と同じ平坦化した名前（#300）。[回帰試験](tests/sat_trace.rs)
- [x] SAT に渡す Alloy の宣言数を事前に確認し、上限を超える場合は種類・件数・上限を対応外の理由として返す。型検査や探索のほかの制約はそれぞれの経路で報告する。[境界の回帰試験](tests/registry.rs)
- [x] SAT は振る舞いと変数の数に比例して長くなる遷移の式も検査する。60 の振る舞いを持つモデルで参照評価器と同じ判定を返す（#303）。[回帰試験](tests/sat_wide_models.rs)
- [x] 答え: 成り立つ・破れる・到達できる・到達できない・空・未確定・エラーと範囲、破れる・到達できるときの深さ（SAT は自分の反例の深さ、ほかは最短の深さ）。boundedの成り立つ・到達できない、予算切れ、エラーをcompleteの答えとして扱わない（0101）。
- [x] 選び方: `auto`はcompleteで答える最初の検査器、名前の指定、`all`は全検査器と食い違いの報告。boundedの否定の答えは、boundより深い反例とは食い違わない（0101、boundは遷移の数: #284）。
- [x] `check_with` は Rust ホストが渡した検査器を使い、宣言した探索範囲と問いの種類を照合する。有界探索の答えは各検査器の範囲で比較する。[回帰試験](tests/checker_registry.rs)
- [x] 検査器間の一致（#286）: `examples/` と `fixtures/` のすべての `.ideal` と、固定 seed の乱数モデル300件で、各検査器を問いごとに別々に実行し、complete の答えどうしの判定と深さ、`bounded`（`steps: k`）の否定と深さ k 以下の反例、bounded の反例と complete の否定、bounded の反例の深さが `steps` 以下で complete の最短の深さ以上であることを照合する（#300）。`deadlock` の問いは complete の答えどうしが一致し、`steps` の範囲で答えない（#274）。panic は失敗、`unknown`・対応外・エラーと時間切れで残った問いは一致に数えない。reference と rprob の経路、SAT の答えが持つ経路、explicit と rprob の時相の循環は `checker-verify` と同じ検証で再生する。SAT の経路がない・読み戻せない・検証できない（予算切れを含む）・再生できない・深さが経路の長さと違うときは失敗にする。`check_with` が宣言や問いと合わない答えを置き換えた `error`（範囲の外の反例など）も失敗にする。未解決の issue の既知の違反は issue 番号付きの一覧に載せ、消えたら一覧から外すまで失敗する。#287 のモデルは除外を明記する。[一致の試験](tests/agreement/main.rs)
- [x] `witness`・`witness --checker rprob`・`witness-step`・`observation-pair` の `--states` は、経路の各手の後の状態を `trace.states` に、その手で値が変わった変数だけを `trace.changes` に加える。手は `initial` から参照評価器で性質を検査せずに再生し、最後の状態は `finalState`（整数の範囲の外、宣言違反の状態を含む）と一致する。一致しない再生はエラーにする。手のない経路は `initial` が `finalState` でなければエラー。lasso の停滞の辺（`null`）は状態を変えず、変化は空。範囲 sort の値・引数・関係のキーは整数として読み、範囲の外の値は再生しない。手書きの4手の経路と、時相の反例・`Scope`・`Declarations`・`witness-step`・観測の対・範囲 sort で確かめ、コーパスで参照評価器が `violated`・`reachable` と答える問（構成とモデルを選んだ589件）でも再生が `finalState` と一致した。コーパスに範囲 sort のモデルはない（#314）。[回帰試験](tests/witness_states.rs)
- [x] `idealis-check capabilities MODEL` は検査器の対応範囲と rprob の経路・循環の探索可否を問いごとに出す。組み込み診断の `witness MODEL Scope` と rprob の対応可否は `scopeWitness` に出す。判定には実行時と同じ対応検査を使い、到達状態は探索しない。[CLI の回帰試験](tests/capabilities.rs)
- [x] `checker-request` と `checker-verify` は外部検査器と IR・判定・経路を交換する。有限の到達・違反に加え、時相の循環反例を再生し、閉路・公平性・進行性を照合する。[回帰試験](tests/external_checker.rs)
- [x] `--question NAME --expect VERDICT` は通常の JSON に加えて CI 用の終了コードを返す。有界の不成立証拠と完全探索が必要な判定を区別し、未確定を成功にしない。[回帰試験](tests/expectations.rs)

- [x] 予算: 参照評価器は、到達した状態だけでなく、調べた設定と初期状態の候補も予算に数え、組み合わせを1つずつ作る（0101、0100のcrashした2 seed）。
- [x] 通常の参照検査と経路生成は、無条件の `fact`・`init` で固定された値を先に束縛する。競合する ID 割り当てで状態予算2万の判定と深さを明示検査器と照合した。[回帰試験](tests/registry.rs)

- [x] 値（0103）: SATはrecordのモデルに対応しないと宣言する（整数は #322 の項目）。明示状態は、否定の答えの前に組み込みの`Scope`を検査し、状態が整数の範囲の外へ出たら未確定と答える。
- [x] 明示状態の組み込みの `Scope` と `Declarations` の答えは問いによらないので、同じ変換結果・歩数・予算の答えを次の問いに使い回す。構成ごとにすべての性質を問う実行で、否定の答えのたびに状態空間を探索し直さない。[単体試験](src/checkers.rs)

- [x] 明示状態の破れる・到達できるの深さは、rtlc が返す反例の遷移の数。`transition` を破る手が以前に訪れた状態へ戻る場合も、その手までの遷移の数を返し、参照評価器・rprob の深さと再生した経路の長さに一致する（#292）。[回帰試験](tests/transition.rs) · [固定入力](../../fixtures/transition-depth/back-to-initial.ideal)

- [x] 実装の照合（`conform`、0102）: 参照評価器を正本に、設定ごとに実装の初期状態がモデルの初期状態であること、到達する各状態で各action instanceの受け付けと次の状態が一致することを、幅優先で確かめる。答えは一致・bounded（設定の上限）・不一致（最短のcommandの列、期待と実測）・invalid（JSON Schemaに合わない答え）・空・未確定（呼び出しの予算）・エラー。driverは同じプロセス（生成したRustのtrait）か、JSON Linesの外部プロセス（生成したTypeScriptの`serve`）。
- [x] 観測した値だけの照合（`conform_observed`、#310）: 状態変数と引数のない `derive` の名前を並べ、実装はその項目だけを報告する。変数は状態の JSON Schema で検査し、`derive` は集合として比べる（スカラーは1要素、`null` は空集合）。観測が同じモデルの状態はすべて候補に残し、どれかが実装の示す値に進めば一致、どれも進まなければ不一致（期待が複数なら `anyOf`）。拒否では候補を絞らない。経過時間を隠す実装は一致し、1単位遅れて諦める実装は不一致、観測にない項目は invalid、未知・重複の名前は driver を呼ばずに error。候補を最初の1つに絞ると、Seen から始まる実装を Waiting と比べて誤って不一致になる。[回帰試験](tests/conform_observed.rs) · [文書](README.md#conform-what-the-implementation-shows)
- [x] 操作の結果の照合（#395）: モデルの操作に `-> 名前: 型` があれば、`conform` と `conform_observed` は受け付けた手の結果もモデルと比べ、違えば `a different result 名前` と両方の値を示す。結果は状態の数と性質の判定を変えない。駆動部は `Driver::answer` で `Reply { accepted, state, result }` を返し、JSON Lines では応答に `result` を足す。結果は JSON Schema の `Results` で先に検査し、合わなければ `invalid`。結果を返さない駆動部は `error`。`refines`・`validate`・`pbt-*` は結果を比べない。[試験](tests/results.rs)
- [x] モデル間の refinement（`refines`、#323）: 詳細モデルの到達可能な初期状態と手を、抽象モデルの変数（詳細モデルの同名の変数か引数のない `derive`）を通して見て、初期状態が抽象モデルの初期状態であり、各手が抽象モデルの手か抽象変数を変えない足踏みであることを検査する。違反では詳細モデルの構成・手の列・抽象変数の前後を返す。抽象モデルの構成は構成の関係の値が同じものを選び、なければ error。状態の予算切れは unknown。安全性だけを検査し、公平性と抽象モデルの性質は検査しない。2つの counter の合成が出力だけの平らなモデルを refine すること、二項関係の値の違反、構成の対応も確かめた。[回帰試験](tests/refines.rs) · [文書](README.md#check-that-a-detailed-model-refines-an-abstract-one)
- [x] 整数の範囲を限らない帰納法（`inductive`、#323）: 有限の sort の個体を scope の中で展開し、整数を範囲のない Int にして、各 invariant が初期化と各手で保たれるかを rusmt で検査する。帰納的でなければ CTI（構成・状態・手）を参照評価器で確かめてから返し、確かめられなければ error。予算切れは budget、rusmt が解けない式は rejected、断片の外は unsupported で、どれも inductive にしない。`--config` がなければ構成の rel を固定せず、構成の scope が違えば scope ごとに検査して invariant ごとに最も弱い答えを採る。有限の個体の組の `#`、`closure`・`reachableFrom`・`withoutKeys` は断片に入る（plan 0176）。節点が 16 を超える到達は順位つきの到達集合で表し、全体の閉包は節点 46 まで（plan 0177）。範囲への所属、`choose`、リテラルの整数の集合の `min`・`max`・`#`・量化も断片に入る。整数の集合は `scope Int` の整数ごとの Bool で表し、その関係の名前を `bounded` に返す（要素は scope の中に限る）。符号化できない invariant だけを unsupported にし、残りはそれを仮定せずに検査する。2 変数以上の線形の式は rusmt の一般 LIA で解く。record と data の値は欄の値の組で表し、refinement を各状態の制約にする（整数の欄を持つ record の集合は除く）。variant の値はタグと payload で表す。列は長さ `max` までの要素の並びで表す（値の雛形が 4096 を超える列は除く）。範囲のない整数の量化は `scope Int` の値ごとに展開する。record の sort の量化・`select`・`sum`・`map` は、その値か束縛する集合の行ごとに展開する（#385）。空の集合からの `choose` は参照評価器と同じく評価エラーとし、invariant・初期条件・手がそれを起こす状態や手を CTI にして、参照評価器のエラーで確かめる（#320）。`and`・`or`・`implies` は参照評価器と同じ順に短絡して評価し、偽の前提の後ろの `choose` はエラーにしない。量化の本体はすべての要素で評価するとみなすので、参照評価器が途中で止まる場合は `error` になりうる。エラーになりうるモデルでは補題を探さない。CTI がある invariant があれば、可変の関係の行と、関係やキーが空でないことを文字とし、64 までに収まる分だけ整数の変数と `scope Int` の定数の等式、キーで引いた値と変数の等式も文字とする 1〜2 文字の節を候補にして Houdini 法で補題を探し、補題と合わせて示せた invariant を `strengthened` にする。行は原子のものを先に、record と列の値のものは残った invariant にだけ使う。それでも残る invariant は、IC3 と同じく CTI の状態の文字から長さを限らない節を作って塞ぐ（plan 0178）。rusmt は各条件を節学習（`solve_cdcl`）で解く。試作と corpus の結果は plan 0170 と 0176。[回帰試験](tests/inductive.rs) · [文書](README.md#check-that-invariants-are-inductive-over-unbounded-integers)
- [x] `/` と `%`（#384）に参照評価器・explicit・rprob が同じ答えを返す。SAT は対応外と答える。`inductive` は商を補助の整数で表し、倍数であることの帰納は `budget` になりうる。config だけが値を決める const の除数は、`--config` がなければ正の整数とし（どの config もそうする）、商と余りは正の除数すべてで成り立つ線形の範囲（0 と値のあいだ、除数未満なら 0、除数以上なら 1 以上）だけで縛る。真の値を含む近似なので `inductive` の答えは保たれ、正確な値が要る CTI は確かめられない。IR は `div`・`mod`。[回帰試験](tests/division.rs)
- [x] レコードをキーにした関係（#385）に参照評価器・explicit・rprob が同じ答えを返す。`scope Int` の外のキーは `scope_exit`、`where` に反するキーは `Declarations` の違反。rprob は計算したフィールドを持つキーを、SAT はレコードキーを対応外と答える。`inductive` はキーの値ごとに行を作り、整数のフィールドを持つキーの関係を `bounded` に返す。範囲の sort の端を config だけが決めるモデルは、`--config` がなければ config ごとに検査して invariant ごとに最も弱い答えを採る。範囲の sort のフィールドを持つレコードは値の集合が決まり、`one` のキーと量化に使える。範囲の外は `Declarations` の違反。JSON のキーはレコードの JSON 文字列で、Schema・`validate`・IR が扱う。[回帰試験](tests/record_keys.rs)
- [ ] レコードをキーにした関係の Rust・TypeScript・Go・MoonBit バインディング。`generate` は理由を示して断る。
- [x] `generate`: モデルからRustのtrait、TypeScriptの型とdriver、Goのinterfaceとdecoder（0104）、MoonBitのtraitとdecoder・`Server::handle`（0105）、JSON Schema、到達できる状態を生成する（0102）。JSON Schemaの検査は、生成するキーワードだけを扱う`schema::validate`で、知らないキーワードはエラーにする。
- [x] `generate <model> typescript-types` は値・設定・状態・操作の型宣言を生成する。`--public` で操作をプロジェクトの公開リストに絞れる。[CLI の回帰試験](tests/public_bindings.rs) · [Workers での利用例](../../examples/model-patterns/worker-microblog/README.md#idealis-から接続面の型を生成する)

- [x] `generate <model> source-view [--spec FILE]` は検査済み IR、元のファイルごとの説明、状態宣言の所有者・型・ポートの読み書きを返す。`--spec` で渡した仕様のドメイン境界と、インスタンスの所属（仕様の `models` を名前空間へ解決したもの）、仕様の用語が結び付く宣言も返す。[Studio の利用例](../../tools/idealis-studio/README.md#model-descriptions)

- [x] 核のIRのJSON（version 1、`ir`、0108）: Idealis の型検査前の構文木。式・論理式は`op`で区別する木、知らないtag・欠けたfield・知らないfieldは拒む。`idealis-check generate <model> ir`で書き、`.json`の入力は`idealis_model::validate`で型検査してから検査器に渡す。adapterが写せなかった部分は`omitted`。
- [x] IR の版をフィールドや式の型より先に検査する。初期の Pkl IR を固定して現行ソースの判定と到達経路に照合する。[固定入力](../../fixtures/rcheck/ir-compat/README.md) · [回帰試験](tests/ir.rs)
- [x] 明示的な集合の和と差は `set_union`・`set_difference` として IR に運ぶ。算術の `add`・`sub` と区別し、負数を含む集合の所属と更新を参照検査器・明示検査器で照合する。[回帰試験](tests/ir.rs)
- [x] `sum(x: S | e)` の変数・定義域・本体を IR（`"op": "sum"`）に運び、読み戻した型検査で sort を求め直す。元のモデルと同じ判定を返す。参照評価器・明示検査器・rprob の判定を手で展開したモデルと照合し、SAT は対応外を返す（0166）。[回帰試験](tests/sum.rs)
- [x] SAT は `scope Int` の整数のモデルに答える（#322）。holds・unreachable の前に Alloy の `Scope` の命令を検査し、`steps` の内側で範囲の外に出る trace があれば、明示検査器と同じく `scope_exit` の診断を付けて unknown にする。反例の経路は Alloy の整数の atom（10進の文字列）を整数として読み戻し、整数の引数は範囲の値から選ぶ。値が 5 bit に収まらないモデルは、桁あふれで誤った判定を出す代わりに対応外と答える。引数の集合が範囲の外の整数を含みうるモデルは、ほかの検査器と同じ理由で対応外（#321）。[回帰試験](tests/sat_integers.rs) · [引数の集合](tests/set_domain.rs)
- [x] `map(k: K | e)` の変数・定義域・本体を IR（`"op": "map"`）に運び、読み戻した型検査で sort を求め直す。参照評価器・明示検査器・rprob の判定を手で展開したモデルと照合し、SAT は対応外を返す（#318）。[回帰試験](tests/map.rs)
- [x] 変更後の関係を実引数にした `derive` と、`let` で名付けた関係を読むモデルで、参照評価器・明示検査器・rprob が、条件で書き下したモデルと同じ判定と深さを返す（#387）。[回帰試験](tests/what_if.rs)
- [x] `fold(x: S, acc = init | e)` を IR（`"op": "fold"`、`var`・`acc`・`domain`・`init`・`body`）に運び、読み戻した型検査で sort を求め直す。参照評価器・明示検査器・rprob の判定が一致し、SAT は対応外を返す（#386）。`inductive` は列の値ごと、または fact か config で端が決まる範囲の要素を順に展開し、累積値は値が 16 個までは前の値の項のまま、それを超えたら補助の変数で表す。[回帰試験](tests/fold.rs)
- [x] 集合のリテラル `{a, b}` は型検査で `set_union` の連鎖になって IR に運ばれる。量化と `select` の束縛の集合の式は任意フィールド `domain` に運び、読み戻した型検査で sort を求め直す。`config` の固定に書いたリテラルは値の固定になる。参照評価器・明示検査器・rprob が同じ判定を返す（#242）。[回帰試験](tests/set_literals.rs)
- [x] 範囲 `lo..hi` は IR の `range`（`low`・`high`）、`max`・`min` は `max`・`min`（`of`）に運び、単項の `-e` は `sub` になる。範囲・単項の `-`・`max` で書いたモデルと、比較・`0 - k`・量化したガードで書いたモデルで、参照評価器・明示検査器・rprob の判定・網羅度・深さが一致する。`scope Int` を超えうる範囲も、`in`・`not in` の右辺なら3つの検査器が比較の形と同じ判定を返す（#267）。[回帰試験](tests/int_ranges.rs)
- [x] 範囲の sort `entity Month = 1..maxMonth` は IR の任意フィールド `ranges`（`name`・`low`・`high`）に運び、読み戻した型検査で端の固定を求め直す。端を `config` で 2 と 3 に固定したモデルと `enum` と `rel index` で書いたモデルで、参照評価器・明示検査器・rprob の判定・網羅度・深さが一致し、SAT は範囲の sort の理由で対応外を返す。反例と JSON Schema は範囲の atom を整数で書き、二項関係のキーは整数の10進表記。`validate` と経路の再生はその値・引数・キーを整数として読み、範囲の外の値は `invalid input`。Rust・TypeScript・Go・MoonBit のバインディング生成は `range sort Month: … bindings have no type for integer atoms yet` で拒否する。`explain` は範囲の外の値を `Month = 1..maxMonth` の範囲の外として説明する（#271）。[回帰試験](tests/range_sorts.rs)
- [x] 範囲 `lo..hi` は IR の `range`（`low`・`high`）、`max`・`min` は `max`・`min`（`of`）に運び、単項の `-e` は `sub` になる。範囲・単項の `-`・`max` で書いたモデルと、比較・`0 - k`・量化したガードで書いたモデルで、参照評価器・明示検査器・rprob の判定・網羅度・深さが一致する。`scope Int` を超えうる範囲も、`in`・`not in` の右辺なら3つの検査器が比較の形と同じ判定を返す。引数を取る `derive` の引数が範囲や `max` の中に入っても、呼び出しを書き下したモデルと判定が一致する（#267）。[回帰試験](tests/int_ranges.rs)
- [x] `choose` を IR の `choose`（`of`）に運び、読み戻した型検査で要素の sort と空でないかを求め直す。空集合の `choose` は `--checker all` で `error`、`witness` で `error`、`dead-code`・`coverage` で `evaluation_error` の診断になり、`explain` と `pbt-cases` は中断を報告する。再現モデルで参照評価器と explicit が同じ要素を選び、ガードで空でない集合では4つの検査器が一致する（#320）。[回帰試験](tests/choose.rs)
- [x] 評価エラーの `error` には `evaluation_error` の診断を付け、完全な探索の確定した判定と並んだら不一致とする。`checker-verify` は評価できない反例や lasso を拒み、`observation-pair` は `error` を返す（#320）。[回帰試験](tests/choose.rs)
- [x] 行の置き換え `r[k] = e` を含むモデルで、4つの検査器が書き下した `withoutKeys(r, k) + k -> e` と同じ判定を返し、右辺の条件は `coverage` と `branches` に更新の分岐として出る（IR と分岐マップからも同じ）。`e` が空でありうる `r ++ k -> e` は読み込みの型エラーで終了コード2（#318）。[回帰試験](tests/row_assignment.rs)
- [x] `select` の変数・型・述語を IR に運び、参照検査器と明示検査器の到達判定を照合する。ralloy の集合内包は対応外として報告する。[回帰試験](tests/ir.rs)
- [x] `without_keys` を IR に運び、キーが値を共有する場合と削除対象が存在しない場合を参照・明示・SAT の各検査器で照合する。[回帰試験](tests/ir.rs)
- [x] `closure` を IR の式のタグとして往復し、二項関係として型検査する。[IR の往復テスト](tests/ir.rs)
- [x] `entity` の用語定義と翻訳を IR の任意フィールド `entity_definitions` と `entity_translations` に写す。`generate glossary` は既定の説明を、`generate glossary-localized` は全言語を返す。定義を持たない IR も読める。[IR の往復テスト](tests/ir.rs)。
- [x] `data` の宣言形式を IR のレコードに保持し、読み込み時に構成を検査する。TypeScript では異なる `data` を代入で混同できない型を生成する。[回帰試験](tests/data_types.rs)
- [x] `generate <model> dictionary --spec FILE` は `.spec.ideal` の `vocabulary`・`specification` または JSON の用語を読み、用語の `model = [{ path, name }]` が指す宣言を接続後の名前（部品ならインスタンスごと）で出力する。宣言がない、または用語の種類と違えば誤り。IR は用語の対応を持たない（#326）。[辞書の CLI テスト](tests/dictionary.rs)
- [x] `idealis-check dead-code` は参照評価器で、到達する状態で成立するガードを操作ごとに調べる。`--instances ACTION` は選んだ操作の引数の組を最大4,096件まで個別に調べる。未確定、空、IR の欠落をデッド扱いしない。[到達性の CLI テスト](tests/dead_code.rs)。
- [x] `idealis-check deadlock` は操作の全引数のガードを調べ、有効な操作がない到達状態の経路を返す。`--unless` で完了条件を指定し、初期状態なし・未確定・宣言違反を区別する。[回帰試験](tests/deadlock.rs)
- [x] `deadlock --ignore-stutter` は有効な操作が同じ状態を返す場合も停止候補にする。状態が変わる操作、範囲外への遷移、宣言違反を生む遷移が残っていれば、その状態を停止と判定しない。[再利用バリアの対照](tests/deadlock.rs)
- [x] モデルの `deadlock` の性質を、すべての構成で参照評価器・explicit・rprob が検査する。SAT は `the SAT lowering does not compile deadlock properties` で対応外。`steps` の上限では答え直さない。`deadlock` コマンドは同じ探索で答え、`--config` を受け付ける。IR の検査の `kind` は `deadlock`。外部の検査器の反例は最後の状態に有効な操作がないことを再生して確かめる。`impact` は状態を読み書きする操作を、その性質に影響する操作として返す。部品の `deadlock` はインスタンスの名前空間に移り、合成したモデル全体で検査する（#272）。[回帰試験](tests/deadlock.rs) · [外部の反例](tests/external_checker.rs) · [影響の試験](tests/impact.rs)
- [x] `idealis-check witness MODEL QUESTION --checker rprob` は有限 atom・整数・関係の探索が得た状態・遷移・宣言の経路を共通の JSON 形式で返す。[rprob の再生試験](../rprob/tests/witness.rs)
- [x] `idealis-check branches` はソースの条件付き更新群と入れ子の前提を追い、成立・不成立の各枝への経路または到達不能・空・未確定を返す。[CLI の回帰試験](tests/branches.rs)
- [x] `idealis-check impact` は接続後の状態名から、操作・導出式・検査の静的な参照をソース位置付きで逆引きする。仕様を渡すと規則とモデル単位の実装・テストへのリンクも返す。[回帰試験](tests/impact.rs)
- [x] `idealis-check coverage` は一回の参照探索で全操作と条件付き更新群の到達性をまとめる。空・未確定・宣言違反を区別する。`generate branch-map` で元ファイルと分岐の入れ子を保存し、IR を使う `coverage` と `branches` に渡せる。[CLI の回帰試験](tests/coverage.rs)
- [x] `coverage --instances` は同じ探索で引数の組を集計する。列挙上限を超える操作は一覧を省略し、到達不能とは別に診断する。[CLI の回帰試験](tests/coverage.rs)
- [x] 代入の右辺が直接 `if` の場合は then・else と連続した条件式を `kind: value` として報告し、分岐マップ v2 で保存する。v1 は更新グループの情報を読み込める。[CLI の回帰試験](tests/branches.rs)
- [x] 更新の `let` が `if` で始まり、代入式の値として使われる場合は、複数の利用箇所を元の `if` の一行にまとめる。分岐マップ v3 は式へのパスを保存し、v1・v2 も読み込める。述語だけでの利用は対象外。[範囲応答と利用箇所の回帰試験](tests/branches.rs)
- [x] レコードのフィールドなど、更新の値を組み立てる式の内側の `if` も集計する。直接書いた分岐へのパスは分岐マップ v4、`let` から展開したパスは v3 で表す。述語内の評価は対象外。[HTTP 304 と範囲応答の回帰試験](tests/branches.rs)
- [x] 更新グループと代入の右辺で直接連なる `if` の `then`・`else` に `expect unreachable` を書ける。`idealis-check coverage` は到達したときに経路付きで不一致を返し、予算切れは未確定にする。理由は分岐マップにも残る。[CLI の回帰試験](tests/coverage.rs)
- [x] `idealis-check traceability` は idealis-spec の規則・節とモデルの検査を双方向に引き、期待判定と現在の証拠を返す。Markdown の本文、リンクなし、探索の未確定、モデルの違反を区別する。[自己モデルの回帰試験](tests/traceability.rs)
- [x] `idealis-check law-check` と `spec-check` は、law の例の判定と、claim を検査した条件（scope・fairness・判定）を law の limits と並べて返す。uncalibrated は `--require-calibration` のときだけ未確定にする（0145、0146 で採用）。[回帰試験](tests/law_check.rs)
- [x] `idealis-check witness-step` は操作名・引数・前後状態の条件に合う遷移を探し、その操作を末尾に持つ経路を返す。到達不能、空、予算切れ、スコープ逸脱を区別する。[回帰試験](tests/witness.rs)
- [x] `record-itf` と `replay-itf` は有限の状態観測を ITF で保存・再照合する。一致、最初の差分、記録不足や不正な操作を区別し、符号付き64ビット整数と列の順序を保持する。[CLI の回帰試験](tests/itf_replay.rs)
- [x] 操作が0件の ITF では初期観測1件を照合する。観測がなければ入力エラーになる。[CLI の回帰試験](tests/itf_replay.rs)
- [x] 参照探索は大きな構造値の操作引数を一件ずつ生成する。`witness`、`witness-step`、`dead-code` は `--max-arguments` で試行数を指定できる。引数予算を使い切った場合、全探索の結論と既に見つけた経路を区別する。[CLI の試験](tests/witness.rs)

- [x] `idealis-check observation-pair` は同じ設定の単独モデルで、指定した到達条件を満たし、観測フィールドが等しく内部フィールドが異なる二経路を返す。予算切れで組が見つからなければ unknown。[CLI の回帰試験](tests/witness.rs)。
- [x] `observation-pair` の `comparison: "history"` は、同じ設定内で初期状態と各操作後の全観測を比較する。途中の観測が異なる組を除き、予算切れやスコープ逸脱を到達不能にしない。[履歴比較の試験](tests/witness.rs)。
- [x] 履歴比較の `silent` は操作名ごとに観測を省き、異なる手数で同じ公開観測列を出す経路を返す。結果の操作列と最小合計手数には内部操作も含む。[内部リトライの試験](tests/witness.rs)。
- [x] 履歴比較の `emit` は操作引数と前後状態を持つ条件式で、名前付きイベントの有無を決める。公開時はイベント名と観測フィールドを比較する。[条件付き通知の試験](tests/witness.rs)。
- [x] 履歴の各経路は、名前付きイベントの操作番号と射影値を `events` で返す。ローカル HTTP の実行では各操作までのイベント列を照合する。[実行試験](../../tests/model-patterns/retry-threshold.test.ts)。
- [x] `derive` をソースと JSON IR の両方から `witness-step`、`observation-pair` の観測・区別・通知条件に参照できる。導出された通知値は組の配列で返す。[IR とクエリの往復](tests/witness.rs) · [HTTP の照合](../../tests/model-patterns/retry-threshold.test.ts)。
- [x] `idealis-check lean-oracle` は、参照評価器が完全探索できた非空のモデルから設定と状態を抽出し、別の Lean ファイルに JSON で渡す。偽の観測と実行エラーを区別する。[入出金の命題](../../formal/rmodel/Bank.lean) · [oracle の CLI テスト](tests/lean_oracle.rs)。
- [x] adapterの差分テスト（0108）: roracleで、Idealis の文の判定を基準に、adapterのIRの判定を照らす。unsupported・omittedはunknown、拒まれたIRはerrorで、一致に数えない。
- [x] `import` で読むファイルの一覧を一つの Idealis モデルとして型検査し、チェッカーと生成器で共有する。出金と単一任期の Raft 選挙で確認する。
- [x] 同じ部品を異なる名前空間に接続し、部品の宣言と共有変数へのポートを解決する。構成の型検査後に権限外の状態参照・操作代入と共有変数の二重書き手を拒否する。導出式を展開した状態参照も照合する。[東西の保存と配信](../../examples/model-patterns/offline-merge/two-stores/README.md) · [回帰試験](tests/linked_projects.rs)
- [x] manifest の `exports` から、Rust・TypeScript・Go・MoonBit と JSON Schema の公開コマンドを `generate ... --public` で生成する。内部操作を含む検査と証拠経路も保持する。[回帰試験](tests/public_bindings.rs)
- [x] 接続時にポートの型・多重度を照合し、部品の読み書き権限を使う。[回帰試験](tests/components.rs)
- [x] `idealis-check contracts` はリンク後の有限探索で部品の仮定・保証・到達条件をまとめて調べる。型が合う書き手による仮定の違反、成立する保証に対する未到達の入力例、予算切れを区別する。[回帰試験](tests/components.rs)
- [x] `idealis-check refinements` は rusmt で `data ... where` の値の存在を調べ、型そのものと今回の整数スコープの結果を返す。レコードの入れ子と variant のペイロードを扱い、具体値は生成デコーダーの JSON 形式で返す。予算切れは `unknown`。[CLI の回帰試験](tests/refinements.rs)
- [x] `data ... where` を JSON IR に保持し、参照評価器・TLA+ 経由の明示検査・rprob と `validate` で適用する。`generate <model> pbt-data-cases|pbt-data-typescript` は比較の境界の前後を値デコーダーの試験用 JSON と fast-check のプロパティにする。有限スコープから足場となる値を選び、成立・不成立の対が得られた比較を出力する。[回帰試験](tests/data_types.rs)
- [x] `generate <model> pbt-cases|pbt-typescript` は完全探索できる有限範囲から、隣接整数、一遷移、隣接入力後の一操作で受付が変わる組を導出する。再生用 JSON と fast-check のプロパティを生成する。探索未完了・不正・境界例なしはエラー。[CLI のテスト](tests/linked_projects.rs) · [TypeScript の正常・故障対照](../../tests/idealis-check/withdrawal.pbt.test.ts)
- [x] `generate <model> pbt-go` は `generate <model> go` の interface を実装する関数を受け取り、同じ境界例を Go の fuzz seed として再生する。[Go の出金実装と故障対照](../../tests/idealis-check/go/withdrawal/withdrawal_test.go)
- [x] IR の `reachable_from` は根と辺の式を保持する。構造を往復し、idealis-check で同じ到達性を検査できる。[差分テスト](tests/witness.rs)。
- [x] IR の `keys` は関係式を保持する。読込時に二項関係であることを型検査する。[往復と拒否の試験](tests/ir.rs)。
- [x] CLI は `omitted` を含む IR の検査を拒否する。どの遷移や前提を落としたかの情報は診断に出す。[欠落した遷移の回帰テスト](tests/ir.rs)。
- [x] コマンド JSON の `kind` は操作名を持つ。同名の引数は `$kind` に写し、証拠経路、PBT、validator、生成する Schema と4言語のデコーダーで使う。[回帰試験](tests/witness.rs)。
- [x] 証拠経路と状態出力は、集合を要素の JSON 表現の順に揃える。列の `$sequence` は要素順を保ち、`validate` は順不同の集合を受け付ける。[回帰試験](tests/witness.rs)。
- [x] `Validator` と `idealis-check validate` は入力値、設定、初期状態、現在のガード、遷移の範囲と不変条件を実行前に確認する。Rust の `dispatch` は実装の応答も照合し、不一致でそのセッションを無効にする。[処理前の検査](tests/validation.rs)。
- [x] `validate` が観測した状態と手順を制約する性質は、期待（`expect` と選んだ構成の上書き）が `holds` の不変条件と遷移の性質だけ。`violated` を期待する性質は制約にせず、`reachable` と時相の性質も制約にしない。IR は `expectations` に期待を保持し、往復しても判定と `validate` の結果は変わらない。存在しない性質や種類に合わない期待は読込時に拒否する（#245）。[構成の試験](tests/configs.rs)
- [x] `idealis-check validate` は要求の `derive` で指定した導出式を操作の前後で評価する。導出値は状態のスキーマから独立した組の配列として返す。[表示の照合](../../tests/model-patterns/patterns.test.ts) · [CLI の回帰試験](tests/validation.rs)
- [x] `idealis-check validate` で `command` を省略すると、指定した初期状態と操作列を検証し、最後の状態と指定された導出値を返す。[初期画面の照合](../../tests/model-patterns/bootstrap.test.ts)
- [x] 指定値を型に従って読み取り、初期候補や引数候補を列挙せずに事前検査する。単項・二項関係、入れ子の構造値、操作引数、操作付き遷移条件で検査する。[処理前の検査](tests/validation.rs) · [保存キューの再生](../../tests/model-patterns/restored-queue.test.ts)。
- [x] 有限列と値付き variant を IR、状態 JSON、生成型へ渡す。検証と PBT は列の順序を維持する。[回帰テスト](tests/structured_temporal.rs)。
- [x] rtlc で `eventually` と `leads_to` を検査する。時相の反例は周期の開始点を持ち、空や予算切れは合格にしない。参照評価器と SAT は時相の問いに対応しない。[回帰テスト](tests/structured_temporal.rs)。
- [x] `eventually always` と公平性のグループ（`weak (a | b)`）は明示検査器と rprob が答え、IR（`always`、`or`）で往復して同じ判定になる。反例は循環で返し、参照評価器の再生で条件と公平性を検査する。参照評価器と SAT は対応しない理由を返す。[回帰試験](tests/persistence_and_groups.rs) · [外部の反例の検査](tests/external_checker.rs)
- [x] `unless` と `until`（#323）は明示検査器が答え、IR（`until`）で往復して同じ判定になる。`unless` の反例は有限の経路で深さを返し、`until` の反例は循環。`witness` は監視の値を落とし、手を参照評価器で再生する。引数の組ごとに別々に待ち、部品の中の性質は名前空間つきで検査する。rprob も同じ判定を返し、`unless` と `until` の安全性の側の反例は有限の経路。SAT は `unless` と公平性のない `until` に bounded で答え、Alloy の反例を参照意味論で再生する。外部の検査器の `loopStart` のない経路は、`until` と `unless` の安全性の違反としてだけ受け付ける。参照評価器は対応しない理由を返す。[回帰試験](tests/until.rs)
- [x] 参照評価器と rtlc は `transition` を検査し、処理前の validator も同じ性質を照合する。SAT は Alloy 対応範囲の前後状態を steps まで検査する。Alloy の trace は lasso なので、最後の状態から循環の先頭へ戻る手は steps 回の遷移に含めず、最初の steps 回の手だけを検査する（#302 のレビュー）。[lasso の回帰試験](tests/sat_steps.rs)操作指定は前後状態を作る指定操作の各引数に適用する。[遷移の回帰テスト](tests/transition.rs)。
- [x] SAT は有限 atom の条件式を含む不変条件を steps まで検査する。[参照グラフの条件式](../idealis-model/tests/engines.rs)。

## 照合

- [x] corpus（`fixtures/rmodel`・`spec/models`）の32 claimで、`auto`の答えがclaimと一致し、`all`の3つの答えが食い違わない（0101）。

## 非対応・対象外

- [x] 明示検査器の時相反例を、循環位置と停止ステップを保った参照コマンドに変換する。有限の引数の組ごとに付けた遷移名から、実際に選ばれた引数を復元し、全辺を照合する。明示検査器の展開上限がある。[回帰試験](tests/witness.rs)。
- [ ] 明示状態の有限違反を核の値へ戻し、参照評価器で検査し直すこと。SAT の反例は経路に戻し、一致の試験で再生する（#300）が、通常の実行では再生しない。
- [ ] `auto`で、選んだ検査器が未確定のときに次の検査器へ移ること。
- [ ] SMTによる帰納法などの新しい形式化の検査器。
- [ ] 値の集合、実装の状態の一部だけを観測すること。

## 制約と根拠

- [x] 参照評価器が対応しない大きさでは、TLA+の写し方も初期状態を`SUBSET`で数え上げるので、明示状態の予算が尽きやすい。そのときは未確定と答える。

[検査器と選び方](src/lib.rs)、[登録した検査器](src/checkers.rs)、[実装の照合](src/conform.rs)、[テスト](tests/registry.rs)・[実装](tests/domain.rs)を参照。
