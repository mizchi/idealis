# 0129: 状態空間探索の work の計数器と予算を u64 にする

[#137](https://github.com/mizchi/idealis/issues/137)を扱う。基準は 39f7fbfb5（origin/main）。rtlc の `SafetyBounds.maxWork` と、それを消費する計数器は u32 で、work の合計が 2^32 − 1 を超える入力は、TLC が数秒で完了する状態空間でも `bounded / work` で止まる。この iteration は、状態空間探索の work の計数器・予算と、work に比例して増える計数（generated と coverage の計数）を u64 にする型の拡幅である。評価順・短絡・最初に報告するエラー・work の数え方・予算切れの判定は変えない。wire の `maxWork` は JSON の number のままで、受理する範囲を wire と Rust の API で同じく 1 以上 2^53 − 1（`Number.MAX_SAFE_INTEGER`、9,007,199,254,740,991）以下にする。rusmt と idealis-connect の `maxWork`、`maxStates`・`maxDepth`・`maxTemporalNodes`、IR、両 frontend、CLI の既定値は変えない。push と remote merge は含めない。

## 観測（probe。採否の証拠にしない）

39f7fbfb5 の release `idealis-core` を private な target dir に build し、`check-tla`（IR v2）を標準入力から 1 行ずつ渡した（rustc 1.100.0、aarch64-apple-darwin）。入力は #137 の自作の再現（`WorkBudget`、3 変数を 0 から N まで独立に増やし、invariant は `\A i \in 1..K : i >= 1`）と、下に書く小さい対照だけを使う。共有の host（15 core に load average 25〜36）で測ったので、時間は桁の目安で、性能の証拠にしない。

| 入力                                    | maxWork                                | 結果                                                                                                           |
| --------------------------------------- | -------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| 6 状態の counter                        | 1,000,000、4,294,967,295               | complete 6 / 6、work 24                                                                                        |
| 同上                                    | 4,294,967,296、4,294,967,301、2^53 − 1 | `protocol`: ``invalid value: integer `…`, expected u32 at line 1 column …``                                    |
| N = 10、K = 50                          | 1,000,000、4,294,967,295               | complete 1,331 / 3,631、depth 30、work 86,449（`check-safety` の worker 1・2・8 でも同じ）                     |
| N = 150、K = 1000                       | 4,294,967,295                          | complete 3,442,951 / 10,260,451、depth 450、work 3,497,765,609（75.8 秒）                                      |
| N = 150、K = 1300                       | 4,294,967,295                          | `bounded / work` 3,263,873 / 9,723,148、depth 349、work 4,294,967,295（99.7 秒。worker 8 も同じ数で 123.2 秒） |
| `x \in 0..99999`、`Next == UNCHANGED x` | 4,294,967,295                          | complete 100,000、generated 200,000、work 400,002                                                              |

- 状態数と generated は閉じた式で決まる。状態数は (N + 1)^3、generated は 1 + 3N(N + 1)^2、rtlc の depth は 3N（TLC の depth は 3N + 1）。#137 の TLC の記録（N = 150 で 3,442,951 / 10,260,451、depth 451）と一致する。
- work は K について厳密に線形で、傾きは状態数 + 1 だった。N ∈ {10, 20, 30} と K ∈ {50, 80, 1000, 1300} の組で、work(N, K) − work(N, K′) = (K − K′)(状態数 + 1) が成り立った。したがって N = 150、K = 1300 の必要量は 3,497,765,609 + 300 × 3,442,952 = **4,530,651,209**（u32 最大の 1.055 倍）と予測できる。#137 の見積もり（約 4.53e9）と合う。
- 2^32 を超える work を短い時間で使う入力は見つからなかった。`f \in [1..2^20 -> BOOLEAN]` のような一括で課金する経路も、2,048 状態で 4.29e9 work に 98.9 秒かかった。2^32 を超える work を実際に使う検査は unit の suite に入れず、release の recipe に分ける。
- rmodel は個体の scope が 7 まで、`Int` の範囲が 20 個までで、Int の三重の量化の invariant で 1 状態あたり約 1.25 ms だった（idealis-check の explicit、1 万状態で 12.8 秒）。1 状態の work を量化の要素数（20^3 = 8,000）と見積もると、rmodel で 2^32 を超える work を使うには 10 分前後かかる（idealis-check は work を出さないので、work は直接測っていない）。そのため、idealis-check の検査は rmodel を通さず、explicit checker の lowering の後に同じ TLA+ の再現を渡す（下の R7）。

## 予算の状態と不変条件

予算は `(work, maximum)` の計数器で、状態は「予算内」と「使い切り」の 2 つである。拡幅は値の範囲を広げるだけで、表の遷移と不変条件は変えない。

| 状態     | 常に成り立つこと                                                                              | 事象                                     | 遷移                                         |
| -------- | --------------------------------------------------------------------------------------------- | ---------------------------------------- | -------------------------------------------- |
| 予算内   | 1 ≤ maximum、0 ≤ work ≤ maximum、work は受理した `consume(count)` の count の合計、探索は続く | `consume(count)`、count ≤ maximum − work | 予算内、work += count                        |
| 予算内   | 同上                                                                                          | `consume(count)`、count > maximum − work | 使い切り、work := maximum、`budget` のエラー |
| 使い切り | work = maximum、探索は止まり、結果は `bounded / work`、結果の `work` は maximum               | （次の事象はない。探索が返る）           | —                                            |

並列の展開は frontier を batch（worker 数 × chunk 状態まで。chunk は 16〜128）に分け、batch ごとに、その始めの残り B = maximum − work を新しい `WorkBudget` が配る。batch の間は「配っていない量 + worker ごとの貸し + worker ごとの消費の合計 = B」が保たれ、worker は自分の貸し・配っていない量・ほかの worker の貸しの順に取る。取れなければその worker の arena が使い切りになる。batch の後に消費の合計を work に足すので、work ≤ maximum は並列でも保たれる（`docs/rust-safety.md` の「返却する work は上限を超えず」）。worker が使うのは Next の展開の work だけで、invariant は main thread の `accept` が main の arena の予算で検査する。

拡幅で評価の意味が変わらないことの確認:

- maximum ≤ 4,294,967,295 の要求（今受理されるすべての要求）では、work・残り・貸し・配る量はどれも maximum 以下で、u32 でも u64 でも同じ値になる。比べる式（count ≤ maximum − work）と、足す・引く量も同じなので、同じ順に同じ遷移をたどる。結果の status・reason・states・generated・depth・work・violation は同じ値になる。serde_json は同じ整数を u32 と u64 で同じ十進の文字列に書くので、応答は byte 単位で同じになる。また、work の合計が 4,294,967,295 以下で complete になる要求は、maxWork をその合計以上のどの値（2^53 − 1 まで）にしても、すべての `consume` が受理されるので同じ work・同じ応答になる。並列の検査は、予算が尽きない要求でこれが成り立つ（予算が尽きる並列の要求は今も worker が取る順に依る。[0120](./0120-forwarding-depth.md) の改訂 r4）。
- 変わる応答は次の 3 種類だけで、どれも今は maxWork の型の拒否（要求の decode の段の serde のエラー）になる要求である。code はどれも `protocol` のまま。
  - maxWork が 4,294,967,296 以上 2^53 − 1 以下の要求は、拒否から検査の結果になる。
  - 2^53 以上 u64 最大以下の要求は、decode を通り、検査の始め（`check_measured` の `max_work == 0` と同じ位置）で `Invalid safety bounds: maxWork exceeds 9007199254740991` として拒否される。`check-tla` では compile のエラーが先に返る。`check-prepared-safety-batch` では、今は要求全体の拒否だが、その job の結果の位置の `error` になる。
  - 負・小数・文字列・u64 を超える数の maxWork は、今と同じく decode の段で拒否され、serde の文言の `u32` が `u64` に変わる。
  - maxWork = 0 は今と同じ `Invalid safety program or bounds`。
- 使い切りで work := maximum とする今の意味は変えない。complete の結果の work は実際に使った量で、`bounded / work` の結果の work は maximum である（これを変えると今の `bounded` の応答が変わる）。#137 の期待 3「結果の `work` が、実際に消費した量を正確に返すこと」との対応は次のとおりで、使い切りの場合は #137 の文言からの逸脱として記録し、owner に確認する（未決事項 4）。
  - complete・違反・deadlock などの、予算が尽きない結果: work は受理した `consume` の合計に等しく、正確である。#137 が問題にした場面（TLC が完了する状態空間）はこちらで、R6 は 4,530,651,209 との一致を求める。
  - `bounded / work`: work は maximum を返す。最後の `consume` は残りを超えたので実行しておらず、実際に使った量は maximum 以下である。返す値は「予算を使い切った」ことを表し、使った量の正確な値ではない。今の `bounded` の応答をすべて変えずに保つため、この意味を残す。

## 候補

速さと簡単さの順に並べる。

1. **u64 を端から端まで使い、範囲 2^53 − 1 を rtlc の `check_measured` の 1 か所で課す（採る）。** Rust の型は u64 にする（ralloy の `max_work: u64` と揃う）。wire の `maxWork` は JSON の number のままである。`check_measured` は、すべての検査（`check`・`check_with_options`・coverage・並列・incremental・graph の書き出し・prepared）が通る private な入口で、今も `max_work == 0` をここで `protocol` にしている。同じ位置で 2^53 − 1 を超える値を `Invalid safety bounds: maxWork exceeds 9007199254740991` の `protocol` で拒否する。そのため Rust の API（`Engine::handle` に Rust の `Command` を渡す場合や、`SafetyProgram::check` を直接呼ぶ場合）と wire（`Engine::dispatch`）は同じ範囲を持ち、`docs/safety-ir-v2.md` の「TS decoder と Rust の wire deserialize・直接構築した IR の検証は同じ範囲を使う」と同じ規則になる。idealis-check で `Budget.work` に 2^53 − 1 を超える値を渡すと、黙って切り詰めず、explicit checker の `Verdict::Error` として見える。JS の number で 2^53 − 1 を超えるものは 2^53 以上の値で、`JSON.stringify` はその値（1e21 以上は指数表記）を書く。前者は検査の始めに、後者は decode の段の serde で、どちらも `protocol` で拒否され、JS のホストには型付きの `PortableCoreError("protocol")` が返る。丸めた値で検査が走ることはない。TS の結果の decoder は、work に比例する計数を `Number.isSafeInteger` まで受理する。
   - 影響の範囲（壊れるもの）: `SafetyBounds.max_work`・`SafetyResult.{generated, work}`・`SafetyActionCoverage.{attempts, enabled, generated, work}`・`SafetyCoverage.unattributed_work` の型が変わり、これらを u32 の変数で組み立てる・読む Rust のコードは compile error になる（rtlc・idealis-core のテストの補助関数など約 15 か所。整数リテラルで書いた約 160 か所は u64 に推論されて変わらない）。rtlc 0.0.1 の公開 API の破壊的変更なので、commit は conventional commits の破壊的変更として書く（release はこの範囲に含めない）。TS で work の 2^32 超を拒否していた検査は、`tests/safety-contract.ts` の 1 行だけが当てにしている（下の「期待値が変わる既存のテスト」）。
2. **1 と同じだが、wire は u64 の全域を受理し、2^53 − 1 の拒否を JS のホストに置く（#137 の候補 1 の書き方）。** bounds を持つ要求は `check-tla`・`check-safety`・`check-safety-parallel`・`check-safety-coverage`・`check-prepared-safety`・`check-prepared-safety-batch`・`check-safety-incremental` の 7 種類あり、JS の Wasm ホストと、テスト・実験の native ホストのそれぞれに検査を置くことになる。置き忘れた経路では、JS の number の丸めた値が検査される。また Go や CLI のような JS でないホストが 2^53 を超える work の結果を作り、それを JS が読めなくなる。JS から見た振る舞い（型付きの拒否）は 1 と同じなので、検査を 1 か所に置く 1 を採る。
3. **範囲を型で表す newtype（例えば 2^53 − 1 以下の `MaxWork`）。** 不正な値を表せなくなるが、`max_work:` を整数リテラルで書いた約 160 か所の struct literal がすべて変わり、u64 の `Budget.work` から組み立てる idealis-check も変える必要がある。wire と API の範囲は `check_measured` の 1 か所で課せるので採らない。
4. **wire を文字列にする（#137 の候補 2）。** 2^53 を超える予算の実例がなく、すべてのホストの JSON の型が変わる。採らない。
5. **u32 のまま、使い切りの後に続きを許す（#137 の候補 3）。** 「1 回の呼び出しが complete を返す」という #137 の期待を満たさない。採らない。
6. **`maxWork` が u32 最大のときだけ reason を「幅の上限」にする（#137 の候補 4）。** 原因は分かるが探索は完了しない。採らない。

## 決めること

- **generated と coverage の計数も u64 にする。** generated は観測した入力のすべてで work 以下だった（上の UNCHANGED の対照で generated 200,000 に work 400,002）。attempts は展開した状態ごとに分岐の数だけ増え、enabled はその一部である。どちらも上限は状態数ではなく、状態数が u32 に収まっても work と同じく 2^32 を超えうる（例えば 344 万状態で分岐が 1,300 個なら attempts は 4.5e9）。generated も状態ではなく遷移を数えるので、重複する後続が多いモデルでは数百万状態でも 2^32 に届きうる。u32 のまま work だけを広げると、release（overflow の検査なし）で `+= 1` が黙って wrap し、coverage の差 `self.result.generated - generated` も wrap する。変えるのは `SafetyResult.generated`、`SafetyActionCoverage.{attempts, enabled, generated, work}`、`SafetyCoverage.unattributed_work`。`states`（`usize`、`maxStates` の u32 で上限）、`depth`（`maxDepth` の u32 で上限）、`distinct`（状態数以下）、展開 cache の hits・misses・writes（展開した状態の数以下）は変えない。generated が 2^32 を超える end-to-end の検査は時間がかかるので置かない（範囲外）。
- **wasm32 は別の経路を作らない。変換の向きを決める。** wasm32 の `usize` は 32 bit で、`Arena::consume(count: usize)` が `(self.maximum - self.work) as usize` のように残りを usize へ狭めると、残りが 2^32 以上のときに下位 32 bit になる。そこで、比較と加算は count を u64 へ広げて行い（`count as u64`。usize から u64 は 32 bit・64 bit のどちらの target でも値を失わない）、u64 を usize や u32 へ狭める変換は使わない。例外は `WorkBudget::consume` の `count -= used as usize` で、`used ≤ count` なので値を失わない。`WorkBudget` は wasm32 では compile されないが、32 bit の native の target でも同じ規則で書く（`requested as u64`、`(count as u64).min(available)`）。wasm32 では、tick ごとに呼ばれる `consume` に `count as u64` の `i64.extend_i32_u` が 1 つ増え、work と maximum の読み書きが i64 になる。増える費用は小さいと見込むが、測らない（下の「性能」）。
- **JS のホストが 2^53 − 1 を超える結果の `work` を受け取ることは、受理した予算の範囲では起きない。** core は 2^53 − 1 を超える maxWork を拒否し、上の不変条件から結果の work ≤ maximum ≤ 2^53 − 1 になる。coverage の行の work は、行の合計 + `unattributedWork` = 結果の work なので、どれも結果の work 以下。generated は観測では work 以下だった。attempts と enabled も、試行ごとに分岐の評価に work を使う限り work 以下になる。どちらも型や検査では保証しない。保証がない値も含め、TS の decoder は `Number.isSafeInteger` を満たさない値を今と同じエラーで拒否し、丸めた数を返さない。結果は `PortableCoreError("protocol", "Invalid safety result count")`、coverage は `PortableCoreError("protocol", "Invalid safety coverage count")`、backend は `PortableCoreError` ではなく `BackendContractError("Invalid backend count")` である（explicit の backend が捕まえるのは `PortableCoreError` だけなので、backend の拒否のセルは `BackendContractError` で書く）。Rust の API の呼び出し側（idealis-check）は u64 を直接読み、JSON を通らない。
- **idealis-check の黙った切り詰めを外す。** `crates/idealis-check/src/checkers.rs` の `max_work: u32::try_from(budget.work).unwrap_or(u32::MAX)` を `max_work: budget.work` にする。2^53 − 1 を超える `Budget.work` は、切り詰めずに `check_measured` の拒否を `Verdict::Error` として返す（R7b）。同じ行の `max_states` と `max_temporal_nodes` の切り詰めは状態の数の上限で、4,294,967,295 状態はメモリに入らないので変えない（範囲外）。
- **CLI の定数は値を変えない。** `crates/idealis-cli/src/bin/idealis/tlc.rs` の `max_work: 10000000` は u64 のリテラルになるだけである。同じ呼び出しの `max_states: 100000` が先に効くので、work の上限を指定するフラグは幅の問題ではなく CLI の機能として別に扱う（範囲外）。
- **rusmt と idealis-connect は変えない。** wire の名前は同じ `maxWork` だが、ソルバーとテスト生成の別の計数である。TS の `testing-wire.ts` の 0xffff_ffff の検査もそのまま残す。

## 仮説と予測（結果を見る前に固定する）

rtlc の work の計数器・予算・work に比例する計数を u64 にし、wire の maxWork を 2^53 − 1 まで受理すれば、#137 の再現 N = 150、K = 1300 は maxWork = 8,589,934,592（2^33）で固定 TLC と同じ状態数・generated の complete になり、u32 に収まる要求の応答は byte 単位で変わらない。

- N = 150、K = 1300、maxWork = 2^33、逐次: `{"status":"complete","reason":null,"states":3442951,"generated":10260451,"depth":450,"work":4530651209,"violation":null}`。work は上の線形の式からの予測で、before の N = 150、K = 1000 の work（評価の run で測り直す）に 300 × 3,442,952 を足した値と一致することを要求する。
- 同じ入力の worker 4（`check-safety` の `options.workers`）: complete、3,442,951 / 10,260,451、depth 450、work は 4,294,967,295 より大きく maxWork 以下（並列の work は逐次と同じとは限らないので、等しさは要求しない。probe の小さい入力では等しかった）。
- 同じ入力の maxWork = 4,294,967,295: before と byte 単位で同じ `bounded / work`（3,263,873 / 9,723,148、depth 349、work 4,294,967,295）。旧い上限での使い切りの意味が変わらないことの対照。
- N = 10、K = 50、逐次: maxWork ∈ {1,000,000、4,294,967,295、4,294,977,296（2^32 + 10,000）、9,007,199,254,740,991} のすべてで、応答が maxWork = 1,000,000 の応答と byte 単位で同じ（complete 1,331 / 3,631、depth 30、work 86,449）。worker 2 は、同じ worker 数の maxWork = 1,000,000 の応答と同じ。
- worker 側に費用を置いた入力（下の `WorkBudgetNext`）の N = 10、K = 50: 同じ 4 つの maxWork で、`check-safety` の worker 1・2 と `check-safety-parallel`（worker 2）の応答が、それぞれの maxWork = 1,000,000 の応答と byte 単位で同じ（before の probe では、worker 1・2・8 と maxWork 1,000,000・4,294,967,295 のどれも complete 1,331 / 3,631、depth 30、work 204,978）。
- maxWork ∈ {9,007,199,254,740,992（2^53）、18,446,744,073,709,551,615} は、検査の始めの `protocol` の `Invalid safety bounds: maxWork exceeds 9007199254740991`（serde の位置の接尾辞はない）。`check-prepared-safety-batch` ではその job の位置の `error`、`Engine::handle` に Rust の `Command` を渡した場合と `SafetyProgram::check` を直接呼んだ場合も同じ文言。maxWork = 18,446,744,073,709,551,616 は decode の段の serde の `protocol`。拒否の後も、同じ native の process と同じ Wasm の instance で次の要求が complete になる。
- 固定 TLC（0119・0120 と同じ v1.7.4、revision 5a47802b、jar の sha256 936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88、`-workers 1`）: N = 150 は 3,442,951 distinct / 10,260,451 generated / depth 451、N = 10 は `WorkBudget` と `WorkBudgetNext` のどちらも 1,331 / 3,631 / 31。
- 既存の入力の応答・IR に差がない（下の「既存の応答の互換」）。Criterion に再現する 10% 以上の後退がない。

2^32 + 10,000 は、下位 32 bit が小さい値である。残りの予算を u32 や wasm32 の usize へ狭める故障では、この値が 10,000 前後に縮み、86,449 を使う小さい入力が `bounded / work` になる。2^53 − 1 の下位 32 bit は 2^32 − 1 なので、狭めても検出されない。そのため小さい入力の Red は必ず 2^32 + 10,000 を含める。

並列の batch に渡す残りを狭める故障（F2）は、`WorkBudget` の配る量だけを縮め、main thread の invariant の検査は正しい u64 の予算で続く。そのため検出には次の前提が要る。最初の並列の batch が、work が (maxWork mod 2^32) = 10,000 以下のうちに始まり、そこから 10,000 までに始まる batch で worker が使う work が、縮んだ配る量（10,000 − その batch の始めの work）を超えること。`WorkBudget`（invariant に量化）の入力では worker の work が 1 状態あたり約 15 で、この前提を満たさず、F2 の下でも正しい応答と byte 単位で同じになる（前提レビューの probe）。そこで worker 側に費用を置いた `WorkBudgetNext` を足す。Next の 3 つの選言のそれぞれの guard に `(\A i \in 1..K : i >= 1)` を置き、invariant は `a >= 0` にしたもので、状態空間は `WorkBudget` と同じである。前提レビューの probe では、最初の並列の batch は work 5,940 で始まり、F2 の下の worker 2 は `bounded / work`（90 / 178、depth 7、work 10,006）になった。並列の予算切れの結果は worker が取る順に依るので、F2 の検出は「complete ではなく `bounded / work`」で判定し、その数は比べない。

## Red（実装の前に置くテスト）

テストを先に置き、before で意図した理由で失敗することを記録する。wire を通るテストは実行時の拒否で失敗する。Rust の内部の型を直接使うテストは、u32 に入らないリテラルの compile error（deny の `overflowing_literals`、``literal out of range for `u32` ``）で失敗し、これを幅による失敗として記録する。共有の入力は `fixtures/work-width/` に置く（`WorkBudget.tla`、`WorkBudgetNext.tla` と、N・K を代入した cfg。前者は #137 の再現そのもの、後者はその量化を Next の guard へ移したもので、乱択は使わない）。

| ID  | 場所                                                                                  | 内容                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | before での失敗                                                                                                                                                 |
| --- | ------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| R1  | `crates/idealis-core/tests/work_width.rs`（新）                                       | `Engine::dispatch` の JSON で、bounds を持つ 7 種類の要求（`check-tla`、`check-safety` の worker 1 と 2、`check-safety-parallel`、`check-safety-coverage`、`check-prepared-safety`、`check-prepared-safety-batch` の job、`check-safety-incremental`）に N = 10、K = 50 を上の 4 つの maxWork で流し、同じ要求の maxWork = 1,000,000 の応答との byte 一致を求める。`WorkBudgetNext` の `check-safety` の worker 2 と `check-safety-parallel` の 2^32 + 10,000 も同じ（F2 の検出のセル）。2^53 と u64 最大の拒否の文言（batch は job の位置の `error`）、同じ 2 つの値を `Engine::handle` に Rust の `Command` で渡した場合と `SafetyProgram::check` を直接呼んだ場合の同じ拒否（API と wire の範囲が同じことの固定）、2^64 の `protocol`、拒否の後の次の要求の complete、maxWork = 0 の今の文言 | 2^32 + 10,000 と 2^53 − 1 が `expected u32` で拒否される。2^53 と u64 最大は wire では文言が違い、Rust の API では u32 のリテラルの compile error               |
| R2  | `crates/rtlc/src/safety_work.rs` の unit test                                         | `WorkBudget::new(4_294_977_296, 2)` で `consume(0, 1) = 1`、`consume(1, 2^30)` を繰り返した合計が残りの全量、最後の `consume(0, 1) = 0`。8 thread が 2^28 ずつ消費した合計が `2^32 + 100_003` にちょうど一致する                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | compile error（u32 のリテラルの範囲）                                                                                                                           |
| R3  | `crates/rtlc/src/safety_values.rs` の unit test                                       | `Arena::new(4_294_967_306)` で `consume(u32::MAX as usize)` と `consume(10)` が受理され work = 4,294,967,305、次の `consume(2)` が `Safety work budget exhausted` で work = 4,294,967,306。同じ形を `fork` した worker の arena と `into_delta().work` でも                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | compile error（同上）                                                                                                                                           |
| R4  | `tests/safety-contract.ts`                                                            | `decodeSafetyResult` が work・generated の 2^32 + 10,000 と `Number.MAX_SAFE_INTEGER` を受理し、`MAX_SAFE_INTEGER + 1` を拒否する。states・depth の 2^32 は拒否のまま。`decodeSafetyCoverageReport` の行の attempts・enabled・generated・work と `unattributedWork` も同じ（合計の保存を満たす報告で）、distinct の 2^32 は拒否。backend の explicit の `bounds.maxWork` と `progress.{generated, work}` も同じで、backend の拒否は `BackendContractError` で確かめる                                                                                                                                                                                                                                                                                                                           | 受理の側が `Invalid safety result count`（coverage は `Invalid safety coverage count`、backend は `BackendContractError` の `Invalid backend count`）で失敗する |
| R5  | `tests/work-width/contract-test.ts`（新、`just safety-test` に足す）                  | Node の Wasm ホスト（`createPortableWasm`）と native ホストで、N = 10、K = 50 を R1 と同じ 4 つの maxWork で Rust frontend の `check-tla`、TS frontend からの `check-safety`、`prepareSafetyProgram` の check、coverage の要求で流す。2^53 の型付きの拒否（`PortableCoreError` の `protocol` と文言）と、拒否の後の同じ instance・process の complete                                                                                                                                                                                                                                                                                                                                                                                                                                           | 受理の側が `expected u32` の `PortableCoreError` で失敗する。拒否の側は文言で失敗する                                                                           |
| R6  | `crates/idealis-core/tests/work_width.rs` の `#[ignore]` の 3 件（release の recipe） | N = 150、K = 1300 の上の 3 つの予測（maxWork = 2^33 の逐次と worker 4、maxWork = 4,294,967,295 の対照）                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | 2^33 の 2 件が `expected u32` で失敗する。4,294,967,295 の対照は before でも通る（Red ではない）                                                                |
| R7  | `crates/idealis-check/src/checkers.rs` の unit test、`#[ignore]`（release の recipe） | `Explicit.answer_lowered` に、値を持たない最小の rmodel と、lowering の代わりに N = 150、K = 1300 の TLA+ を返す closure を渡し、`Budget { work: 2^33, states: 4_000_000, .. }` で `Verdict::Holds`、diagnostics なしになる                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | 切り詰めで u32 最大になり、`Verdict::Unknown` と `Diagnostic::Budget { resource: "work" }` で失敗する                                                           |
| R7b | 同じ test module（`#[ignore]` なし）                                                  | 同じ closure に N = 10、K = 50 の TLA+ を渡し、`Budget.work = 2^53` で `Verdict::Error`、detail が `Invalid safety bounds: maxWork exceeds 9007199254740991` になる（大きすぎる予算が黙って切り詰められず、見えるエラーになる）                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | 切り詰めで u32 最大になり、`Verdict::Holds` で失敗する                                                                                                          |
| R8  | `crates/rtlc/src/safety_coverage.rs` の unit test                                     | `WithCoverage` の行の attempts・enabled・generated・work を u32 最大の直前から始め、`record` 1 回で 2^32 を越えた値になること（generated と work は 2^32 を超える量を一度に渡す）、`finish` に work が 2^32 を超える `SafetyResult` を渡したときの `unattributed_work` が行の合計との差に等しいこと                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | compile error（u32 のリテラルの範囲）                                                                                                                           |

R6 と R7 は 1 件あたり 4.3e9〜4.6e9 work を使い、probe の host で 1 件 100 秒前後かかる。新しい recipe `just work-width-release` に置く。

```sh
cargo test --release --locked --manifest-path crates/idealis-core/Cargo.toml --test work_width -- --ignored
cargo test --release --locked --manifest-path crates/idealis-check/Cargo.toml --lib -- --ignored work_width
```

R7 は crate の外から呼べない `answer_lowered` を使うので、idealis-check の src の test module に置き、名前に `work_width` を含める。rmodel を通す形は、上の観測のとおり 2^32 を超える work に 10 分前後かかるので採らない。

### 期待値が変わる既存のテスト

実装の前にここで宣言する。

- `tests/safety-contract.ts` の coverage の拒否の列の `{ ...row, work: 0xffff_ffff + 1 }`。after では幅ではなく合計の保存の検査で拒否されるので、意図（幅の上限）を保つために `Number.MAX_SAFE_INTEGER + 1` に置き換える。
- 型だけを変えるもの（値と期待値は変えない）: `crates/rtlc/tests/` の `evaluation_stack.rs`・`recursive_actions.rs`・`fold_order.rs`・`operators.rs` の `work: u32` / `max_work: u32` の引数、`coverage.rs` の `sum::<u32>()`、`dead_bindings.rs` の `max_work: u32::MAX`（`u64::from(u32::MAX)` にして値 4,294,967,295 を保つ）、`safety_definition_tests.rs` の `maximum: u32`、`safety_work.rs` の既存の 3 件、`crates/idealis-core/tests/safety.rs` の `check` の引数。実装の前に debug と release の全テストを流し、この分類と違うテストが失敗したら、実装を直すか、評価の前に条件の変更としてこの plan に追記する。

## 人工故障

after の source に 1 つずつ patch を当てた複製で、正常版（after）と同じテストを流す。patch は `evals/experiments/work-width/faults/` に置き、patch と binary の sha256、流したテスト、終了コードを記録する。

| ID  | 故障                                                                                                          | 検出の予測                                                                                                                                                                                                                                                                                                                                                                                                   |
| --- | ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| F1  | `Arena::consume` が残りを `(self.maximum - self.work) as usize` で usize へ狭める                             | native の R1・R3・R6 は見逃す（64 bit では値を失わない）。R5 の Wasm のセルの 2^32 + 10,000 が `bounded / work`（work 4,294,977,296）になって検出する                                                                                                                                                                                                                                                        |
| F2  | 並列の batch ごとに渡す残りを u32 に切り詰める（`u64::from((self.bounds.max_work - arena.work) as u32)`）     | 逐次のセルと、`WorkBudget` の並列のセル（worker の work が小さく、上の前提を満たさない）は見逃す。R1 の `WorkBudgetNext` の `check-safety` の worker 2 と `check-safety-parallel` の 2^32 + 10,000 が `bounded / work` になって検出する（前提レビューの probe では 90 / 178、depth 7、work 10,006）。R6 の worker 4 は 2^32 をまたぐ batch でも配る量が足りて見逃す（R6 の worker 4 は完了の確認として残す） |
| F3  | 結果の work を u32 最大で飽和させる（`search.result.work = arena.work.min(u64::from(u32::MAX))`）             | 小さい入力の R1〜R5 は見逃す。R6 の 2^33 の逐次が work 4,294,967,295 になって検出する。recipe を分けて置く理由の対照                                                                                                                                                                                                                                                                                         |
| F4  | idealis-check の切り詰めを残す（`u64::from(u32::try_from(budget.work).unwrap_or(u32::MAX))`）                 | R7 が `Unknown` / `budget work` になって検出する。unit の suite は見逃す                                                                                                                                                                                                                                                                                                                                     |
| F5  | `check_measured` の範囲の境界を 1 つずらす（2^53 を受理する）                                                 | R1・R5 の 2^53 の拒否のセル（wire と Rust の API）と R7b で検出する                                                                                                                                                                                                                                                                                                                                          |
| F6  | `check_measured` の範囲の検査を外す（u64 の全域を受理する）                                                   | R1・R5 の 2^53 と u64 最大の拒否のセルと R7b で検出する                                                                                                                                                                                                                                                                                                                                                      |
| F7  | TS の `decodeSafetyResult` の work の上限を 0xffff_ffff のまま残す                                            | R4 の 2^32 + 10,000 の受理で検出する。R5 は結果の work が 86,449 なので見逃す                                                                                                                                                                                                                                                                                                                                |
| F8  | TS の decoder の上限を `Number.isInteger` に緩める（safe integer の検査を外す）                               | R4 の `MAX_SAFE_INTEGER + 1` の拒否で検出する                                                                                                                                                                                                                                                                                                                                                                |
| F9  | coverage の 1 つの field を狭める（`WithCoverage::record` の `row.generated += u64::from(generated as u32)`） | R8 の generated の値で検出する。R1〜R7 は行の値が小さいので見逃す                                                                                                                                                                                                                                                                                                                                            |

各故障は、予測した検出のテストが意図した理由（上の列の値）で失敗し、予測した見逃しのテストが通ることを要求する。予測と違う検出・見逃しは、評価の前の条件の誤りとして記録し、テストを足すか予測を直す変更を plan に追記してから流し直す。人工故障の検出を未知のバグの発見に数えない。

## 既存の応答の互換

次を before / after で流し、byte 単位の一致を要求する。許す差は、上の「変わる応答」の 3 種類に入る要求だけで、既存の入力にはない予測である。

- 完全応答の `just evaluator-corpus`（Quint6・TCommit・共有 chain、8 経路・各 4 iteration、plan は `0129-work-width`）と `just evaluator-corpus-summary`。program・結果・work の一致。
- 旧版 156 モデル・1,560 要求の `just temporal-parity`。`maxWork = 1` の `bounded / work` の対照を含め、記録どおりなら一致とする。
- 0120 の 4 経路の driver（`evals/experiments/call-depth/paths-0120.ts`。TS frontend から Wasm と native、Rust frontend の Wasm と native、v1 / v2）を、0074・0075・0119・0120 の入力に before と after の snapshot で流す。全セルの raw の応答・IR・compile の拒否の文言の sha256 の一致を、`evals/experiments/work-width/compare-paths.ts`（新）で数える。frontend を変えないので IR の差も 0 を要求する。
- `just safety-test` と `just portable-test` の既存の契約（期待値は上の宣言のほか変えない）。

## 性能

0063 と同じ条件（20 samples、warmup 0.5 秒、measurement 1 秒、before / after / after / before）で、0119・0120 と同じ 14 関数の kernel（`membership` 2、`search` 8（worker 1 と 8）、`values` 4）を流す。before と after の snapshot は `just compact-functions-freeze` で作り、`just evaluator-kernel` と `just evaluator-summary`（14 件）で比べる。worker 8 の `search` が `WorkBudget` の AtomicU64 と Mutex<u64> を通る。

再確認の規則（測る前に固定する）:

- 14 関数のどれかで after / before の平均の比が 1.10 以上なら、その関数だけを filter に指定して、同じ条件の ABBA を新しい run ID で流す。
- 再確認でも 1.10 以上なら、再現した後退として採用しない。構造体の配置（`Arena` は 8 byte 増える）などを調べ、変更を足すなら条件の変更として plan に追記してから測り直す。再確認で 1.10 未満なら、両方の run を残して採用の条件を満たしたとする。
- 1.10 未満の差は数値を保存するが、改善とも後退とも呼ばない。
- 負荷の前提（測る前に固定する）: 最初の ABBA と再確認の ABBA のそれぞれを、1 分の load average が「論理 core 数 − 8」未満（15 core の host では 7 未満）になってから始める。8 は worker 8 の `search` が使う thread の数である。前提を満たすまで待ってよく、待つ時間に上限は置かない。始めた run は、途中や後で load が上がっても捨てない。開始の直前と終了の直後の 1 分・5 分の load average を run に記録する。
- build・test・benchmark を同時に流さない。負荷を理由に始めた run の結果を捨てず、再確認は比だけで決める。
- Wasm の時間は採否の条件にしない。wasm32 では `consume` に `i64.extend_i32_u` が 1 つ増え、work と maximum の読み書きが i64 になるので、費用は 0 ではない。増分は小さいと見込むが、この iteration では測らない（範囲外）。frontend を変えないので rtla-compiler の bench は流さない。

## 記録と完了条件

run は追記のみ。`evals/runs/0129-*` に、source / binary / 入力・driver・実行順・予算・host・終了コードを保存し、失敗も残す。README の規則に従い、commit するのは iteration が引用する summary だけにし、Criterion の sample、セルごとの出力、log は消した数・バイト数・digest を `reduced.json` に残す。記録する時点で、実行した host の絶対パスとユーザー名を placeholder に置き換える。

予定する run は `0129-red`（before での Red の記録）、`0129-tlc`、`0129-release`（R6・R7 の before と after）、`0129-faults`、`0129-paths`、`0129-corpus` / `0129-corpus-summary`、`0129-temporal-parity`、`0129-kernel` / `0129-kernel-summary`、必要なら `0129-kernel-recheck-N`、`0129-safety`、`0129-usable`、`0129-evaluate`、`0129-loop`。

この iteration は push しないので、CI だけが流す検査も手元で流す。終了前に次を実行する。

- `just check`、`just wasm-test`、`just rtlc-test`、`just idealis-check-test`、`just portable-build` / `just portable-test`、`just safety-test`、`just compiler-test`、`just go-test`（Go の adapter は work の型を持たず JSON を通すだけだが、Wasm の core が変わるので 1 回流す）、`just usable-test`（ホストの decoder を変えるため）。
- `just frontier-safety-test`: 並列と逐次の比較（worker 1・2・4・8、予算の境界、`result.work <= maxWork`）を持つのはこの corpus だけで、上の byte 単位の比較はどれも逐次である（`evaluator-corpus` は worker 1、0120 の 4 経路の driver は worker を指定しない）。
- `just cache-test`: `check-cache-wire.ts` が `backend.ts` の `parseBackendRequest` / `parseBackendResult` を通り、分けた `count` を使う。
- `just expansion-test`: incremental の経路と、Wasm ホストが無効の `check-safety-incremental` を `check-safety` に書き換える経路を通る。
- idealis-core の `cargo fmt --manifest-path crates/idealis-core/Cargo.toml -- --check` と `cargo clippy --all-targets --locked --manifest-path crates/idealis-core/Cargo.toml -- -D warnings`（portable core の変更と、新しい `tests/work_width.rs` のため。`portable-test` は idealis-core の clippy を流さない）。
- `SafetyBounds` を組み立てる・結果を読む crate の build と test: `just rquint-test`、`just idealis-model-test`、`just idealis-spec-test`、idealis-cli を含む `just testing-core-test`。
- TLA safety backend の評価として `just safety-eval evals/runs/0129-safety` と `just safety-replay evals/runs/0129-safety`、ホストの decoder の変更として `just usable-eval evals/runs/0129-usable` と `just usable-replay evals/runs/0129-usable`（AGENTS.md がこの 2 つの領域に求める検査）。
- `just work-width-release`（R6・R7）。
- 共有のテスト（`tests/safety-contract.ts`）を変えるので `just mutation`。
- 実験（`evals/experiments/work-width/`）を足すので `just evaluate` / `just replay-evaluation` と `just eval-loop` / `just replay-loop`。
- 文書を更新して `just support-check` を通す: `crates/rtlc/SUPPORT.md`（7 行目の「maxDepth/maxStates/maxWork は u32」を、maxWork は wire で 1 以上 2^53 − 1 以下・Rust では u64、generated と coverage の計数は u64 に書き換える）、`docs/rust-safety.md`（`maxWork` の範囲と、2^53 − 1 を超える値を Rust の API でも wire でも検査の始めに拒否すること）、`docs/safety-ir-v2.md`（11 行目の「bounds/result の既存 uint32 契約は維持する」に、maxWork と result の generated・work、coverage の計数を除くと書く）。
- `just browser` は任意とする（ブラウザ対応を変えず、Wasm の binary は Node の R5 と同じ）。

次がそろったときに採用する。

- Red から Green。R6 の 4,294,967,295 の対照は before と after で byte 単位で同じ。
- N = 150、K = 1300 の状態数・generated・depth が固定 TLC と閉じた式に一致し、逐次の work が予測の式と一致する。
- 人工故障の検出と見逃しが予測どおり。
- 既存の応答・IR の差が 0。
- 再現する 10% 以上の後退がない。

## 変更するファイル（予定）と差分の見積もり

| ファイル                                                                | 内容                                                                                       | 行数の見積もり |
| ----------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ | -------------: |
| `crates/rtlc/src/ir.rs`                                                 | 5 つの field の u64                                                                        |          約 10 |
| `crates/rtlc/src/safety_values.rs`                                      | `Arena.work` / `maximum`・`Arena::new` / `with_prepared`・`consume`・`ValueDelta.work`、R3 |          約 50 |
| `crates/rtlc/src/safety_work.rs`                                        | `Mutex<u64>`・`AtomicU64`・`take` / `refill` の変換の向き、R2                              |          約 50 |
| `crates/rtlc/src/safety_parallel.rs`、`safety_coverage.rs`、`safety.rs` | `sum::<u64>`、`record` の型、generated の差、`check_measured` の 2^53 − 1 の検査、R8       |          約 60 |
| `crates/idealis-check/src/checkers.rs`                                  | 切り詰めを外す、R7・R7b                                                                    |          約 80 |
| `packages/idealis/src/safety.ts`、`safety-coverage.ts`、`backend.ts`    | work に比例する計数の上限を safe integer に                                                |          約 25 |
| `crates/idealis-core/tests/work_width.rs`（新）                         | R1・R6                                                                                     |         約 220 |
| `tests/work-width/contract-test.ts`（新）、`tests/safety-contract.ts`   | R5、R4 と宣言した 1 行                                                                     |         約 200 |
| 既存のテストの型（上の宣言）                                            | u32 から u64                                                                               |          約 20 |
| `fixtures/work-width/`                                                  | `WorkBudget.tla`、`WorkBudgetNext.tla` と cfg                                              |          約 30 |
| `evals/experiments/work-width/`                                         | `compare-paths.ts`、`faults/*.patch`                                                       |         約 150 |
| `justfile`                                                              | `safety-test` に R5、`work-width-release`                                                  |           約 5 |
| `crates/rtlc/SUPPORT.md`、`docs/rust-safety.md`、`docs/safety-ir-v2.md` | 範囲の記述                                                                                 |           約 5 |

product code は約 105 行（うち TS 約 25 行）、テストは約 540 行、実験は約 150 行。iteration と README の索引は評価の後に書く。

## 範囲外

- rusmt と idealis-connect の `maxWork`: ソルバーとテスト生成の別の計数で、#137 も範囲から外している。必要なら別の issue にする。
- idealis-check の `max_states` と `max_temporal_nodes` の切り詰め、`maxStates`・`maxDepth`・`maxTemporalNodes` の幅、`states`・`depth`・`distinct`・展開 cache の計数: 状態の数で上限が決まり、メモリが先に尽きる。
- CLI（`idealis tlc`）の work のフラグ: 幅ではなく CLI の機能で、`max_states: 100000` が先に効く。
- 1 状態あたりの work を減らす改善（#126 の方向）: 幅とは独立で、別に扱う。
- 2^53 を超える予算（wire の文字列化）と、使い切りの後の再開。
- 使い切りの結果の work を「実際に使った量」にする変更: 今の `bounded / work` の応答を変えるので、幅の変更と混ぜない。
- generated が 2^32 を超える end-to-end の検査: 4.3e9 回の生成に数分以上かかり、型の変更、R8 の coverage の unit test と R4 の decoder の検査で幅を確かめる。`SafetyResult.generated` の `+= 1` 自体は型だけが証拠である。
- Wasm の性能の測定とブラウザでの実行（上の理由）。

## 未決事項

1. 2^53 − 1 の拒否を core の `check_measured` に置く（候補 1）か、JS のホストに置いて wire は u64 の全域を受理する（候補 2）か。この plan は候補 1 を既定にする。JS でないホストに u64 の全域を渡したい要望があれば候補 2 に切り替えるが、その場合は bounds を持つ 7 種類の要求ごとに JS の検査を置く。
2. rusmt と idealis-connect の `maxWork` を別の issue にしてよいか（#137 の確認したいこと 2）。この plan は別にする前提で進める。
3. CLI に work の上限のフラグを足すか。この plan では扱わない。
4. #137 の期待 3 の読み方: complete などの予算が尽きない結果の work は正確で、`bounded / work` の work は maximum（使った量の上界で、最後の拒否した `consume` は実行していない）とする読み方でよいか。この plan はこの読み方で進め、使い切りの場合を #137 の文言からの逸脱として記録する。使った量の正確な値が要るなら、今の `bounded` の応答を変える別の変更として扱う。

## 前提レビューの後に変えた条件

前提レビューは、draft 1（sha256 8cd679e272b2d5ae56a706deb2f1dcba2aa8751e50aea2e049b79cf7bca2f763）を ACCEPT with fixes とし、8 件（High 1、Medium 1、Low 6）を示した。すべてを反映し、それ以外の条件は変えていない。

1. **F2 の検出のセルが働かなかった（High）。** 並列の展開では worker は Next の展開の work だけを使い、invariant は main thread が正しい u64 の予算で検査する。また `WorkBudget` は frontier ごとではなく batch ごとに作られる。invariant に費用を置く `WorkBudget` の入力では worker の work が小さく、F2 の下でも R1 の worker 2 のセルは正しい応答と byte 単位で同じになり、R6 の worker 4 も 2^32 をまたぐ batch で配る量が足りて通る（レビューの probe）。次のように変えた。
   - 予算の状態の段落の「frontier の始め」を batch ごとに直し、worker と main thread の work の分担を書いた。
   - worker 側に費用を置く `WorkBudgetNext`（Next の各選言の guard に量化、invariant は `a >= 0`）を fixture に足し、R1 に `check-safety` の worker 2 と `check-safety-parallel` の 2^32 + 10,000 のセルを足した。その maxWork = 1,000,000 の応答との byte 一致を求める。
   - F2 の検出の前提（最初の並列の batch が work 10,000 以下で始まり、その後の batch の worker の work が縮んだ配る量を超えること）を書き、検出はレビューの probe の結果（`bounded / work`、90 / 178、depth 7、work 10,006）に合わせて「complete ではなく `bounded / work`」で判定する。
   - F2 の検出から R6 の worker 4 を外した。R6 の worker 4 は完了の確認として残す。
2. **終了前の検査に、CI だけが流す suite が抜けていた（Medium）。** この iteration は push しないので、`just frontier-safety-test`（唯一の並列と逐次の比較）、`just cache-test`（`backend.ts` の `count` を通る）、`just expansion-test`（incremental の経路）、idealis-core の cargo fmt / clippy、`SafetyBounds` を組み立てる crate の `just rquint-test`・`just idealis-model-test`・`just idealis-spec-test`・`just testing-core-test`（idealis-cli）を足した。AGENTS.md が TLA safety backend とホストの変更に求める `just safety-eval` / `just safety-replay` と `just usable-eval` / `just usable-replay` も足し、run `0129-safety`・`0129-usable` を予定に加えた。
3. **coverage と generated の拡幅に、2^32 を超える値の振る舞いの証拠がなかった（Low）。** `Recording::record` や `finish` に明示の `as u32` を書いても、どの検査も通っていた。`safety_coverage.rs` の unit test R8（行の attempts・enabled・generated・work と `unattributed_work` が 2^32 を越える）と、generated を狭める故障 F9 を足した。`SafetyResult.generated` の `+= 1` は型だけが証拠であることを範囲外に書いた。
4. **#137 の期待 3 を、読み替えたことを書かずに読み替えていた（Low）。** 「拡幅で評価の意味が変わらないことの確認」に、予算が尽きない結果の work は正確で、`bounded / work` は maximum（使った量の上界）を返すという対応を書き、使い切りの場合を #137 の文言からの逸脱として未決事項 4 に owner への確認を足した。今の `bounded` の応答を変えないために意味を残す理由も書いた。
5. **Rust の API と wire の範囲が違い、そのことを書いていなかった（Low）。** 範囲の検査を `SafetyBounds` の deserialize から `check_measured`（すべての検査が通る private な入口で、今も `max_work == 0` を拒否する位置）へ移し、`Engine::handle`・`SafetyProgram::check` と `Engine::dispatch` が同じ範囲を持つようにした。簡単に置けるので、非対称を文書に残す案は採らなかった。これに合わせて、拒否の文言から serde の位置の接尾辞がなくなること、`check-tla` では compile のエラーが先に返ること、`check-prepared-safety-batch` では job の位置の `error` になることを予測に書き、R1 に Rust の API のセル、R7b（idealis-check の `Budget.work = 2^53` が `Verdict::Error` になる）を足し、F5・F6 を `check_measured` の故障にした。`docs/rust-safety.md` の更新の内容も直した。
6. **backend の拒否の型を誤って書いていた（Low）。** `backend.ts` の `count` は `PortableCoreError` ではなく `BackendContractError("Invalid backend count")` を投げる。「決めること」と R4 を直し、backend の拒否のセルは `BackendContractError` で書くとした。
7. **Wasm を測らない理由が不正確だった（Low）。** wasm32 では `consume` に `i64.extend_i32_u` が 1 つ増え、work と maximum の読み書きが i64 になる。「hot path の命令数は変わらない」を、増分は小さいと見込むが測らない、に書き直した。
8. **再確認の規則を、過負荷の host で判定することになっていた（Low）。** 各 ABBA を、1 分の load average が「論理 core 数 − 8」未満（15 core で 7 未満）になってから始める前提を足した。待つことは許し、始めた run は後から捨てない。開始の直前と終了の直後の load average を記録し、再確認の ABBA の規則は残す。

## 評価の途中で見つけた条件の変更

次の 6 件は、評価の途中で、結果を見た後に見つけた。plan の規則（分類と違うテストの失敗、予測と違う検出・見逃しは、条件の変更として追記してから流し直す）に従ってここに記録する。上の節は変えていない。

1. **型だけを変える既存のテストが 1 つ抜けていた。** `crates/rtla-compiler/tests/partial_order.rs` の 72 行目が、u64 にした `result.generated` を `count as u32 + 5` と比べるので、`just compiler-test` と `just portable-test` が compile できずに終了コード 101 で失敗した。「期待値が変わる既存のテスト」の型だけを変えるものに加え、`count as u32 + 5` を `count as u64 + 5` にする（値は変えない）。`just compiler-test` と `just portable-test` を流し直す。
2. **R8 が F9 を検出しなかった。** R8 の `record` に渡す generated は 3,000,000,000 で、2^32 未満なので、`generated as u32` で狭める F9 は値を変えなかった。R8 の generated の入力を 5,000,000,000 にする。行の generated は 4,294,967,295 から始まるので、期待値は 4,294,967,295 + 5,000,000,000 = 9,294,967,295 である。F9 の下では 5,000,000,000 が u32 で 705,032,704 になり、行の generated は 4,999,999,999 になって検出される。R8 の他の値（attempts・enabled は 4,294,967,296、work は 9,294,967,295、`unattributed_work` は 0）は変えない。R8 は before（u32 に入らないリテラルの compile error で失敗すること）と after（通ること）で流し直し、F9 も流し直す。
3. **F4 と F3 で、予測より多く検出した。** F4（idealis-check の切り詰めを残す）は、予測では R7 だけが検出するとしていたが、R7b も検出した。切り詰めで `Budget.work = 2^53` が u32 最大になり、小さい入力が complete するので、`Verdict::Error` ではなく `Verdict::Holds` になる。F3（結果の work を u32 最大で飽和させる）は、R6 の逐次に加えて R6 の worker 4 も検出した。worker 4 のセルは work が 4,294,967,295 より大きいことを求めるので、飽和した値で失敗する。どちらも予測が弱すぎただけで、故障・テスト・コードは変えない。観測した追加の検出として記録する。
4. **書いたとおりの F8 は、R4 に対して等価な変異だった。** `Number.isSafeInteger` を `Number.isInteger` に置き換えるだけでは、`value > limit` の明示の上限（work・generated は `Number.MAX_SAFE_INTEGER`、それ以外は 0xffff_ffff）が残る。0 以上の値では、`isInteger` かつ上限以下は `isSafeInteger` かつ上限以下と同じなので、どの入力でも結果は変わらない。そこで F8 を、検出される形「`Number.isInteger` に置き換え、work と generated の上限も外す」に書き直す。R4 の `MAX_SAFE_INTEGER + 1` の拒否で検出する予測は変えない。書いたとおりの置き換えだけの形は F8b として、上の理由で等価な変異と記録し、検出を求めない。F8 と F8b を、この定義で流し直す。
5. **Criterion の driver の前提が 1 つ満たせなかった。** `just evaluator-kernel` が使う `kernel.js` は、before と after の bench の source の sha256 が等しいことを assert する。`crates/rtlc/src/benchmarks.rs` は、型だけを変えた 7 行で違う。`Arena::new(u32::MAX)` の 5 か所を `Arena::new(u64::from(u32::MAX))` にし、入力の `generated: u32` を `u64` にし、`Throughput::Elements(u64::from(input.generated))` を `Throughput::Elements(input.generated)` にした。評価では、この assert を両方の sha256 を書き出す記録に変えた driver の複製を使った（元の `kernel.js` からの差は 1 行）。これを plan からの逸脱として記録する。この run は性能の証拠として受け入れる。理由は次のとおり。
   - 7 行はどれも値を変えない。arena の上限は before と after のどちらも 4,294,967,295、throughput の要素数と入力の generated も同じ値である。
   - 測る関数・group・名前・反復の条件と、入力（`crates/rtlc/src/bench-fixtures.json`。run が sha256 を記録する）は同じである。
   - assert が守るのは「同じ bench の定義を両側で測る」ことで、上の diff がそれを満たす。
     受け入れる条件として、run に before と after の bench の sha256、`benchmarks.rs` の before / after の diff とその sha256、driver の複製の差分とその sha256 を残す。committed の `kernel.ts` は変えない。
6. **`just check` を流し直す。** `just check` は、`packages/idealis/src/backend.ts` の書式で失敗した。これは実装の修正で、条件の変更ではない。直した後に `just check` を流し直す。
