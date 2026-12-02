# 0142: 値の全順序と比較可能性に同一参照の早期判定を入れる

[#165](https://github.com/mizchi/idealis/issues/165)の続きの計画。基準は 50c703bae（origin/main、#162・#166・#167・#172・#173 の後）。

#165 の主因だった `contains` の線形走査は、#167（plan 0138）の二分探索で取り除いた。その後も、値の全順序 `Arena::total` と比較可能性の検査 `Arena::comparable` は、左右が同じ Scalar（同じ参照）でも子を最後まで下る。`Arena::equal` は先頭で `left == right` を返すが、この 2 つにはない。この iteration は、同じ 2 つに同じ早期判定を入れる。値・状態・生成・work・エラーの文言は変えない。

## 観測（probe。採否の証拠にしない）

- `total` と `comparable` の呼び出し元は、`Arena::ordered`（集合の構築。全要素を `total` で整列し、隣り合う要素を `comparable` で検査する）、`Arena::function`（関数の key の整列と隣接検査）、`Arena::search`（#167 の二分探索が各 probe で左右を選ぶ `total`）、record の集合の key の整列と、2 つの関数の key を `total` で突き合わせる走査である。
- `total` は rank が同じ集合・関数（tuple と record を含む）で、子を 1 つずつ `total` で比べ、最初に違う子で決める。`comparable` は rank の確認の後、同じ長さの集合・関数の子を 1 つずつ `comparable` と `total` で下る。どちらも、左右が同じ参照でも、共有の子の全体を下る。tuple や record が幅の広い同じ子（同じ参照）を持つとき、1 回の比較の量が共有の子の幅に比例する。#165 の `<<i, x, i + x>>` の欄は整数だけなので、この量は小さい。
- 変更を入れた木と基準の木を、release の `rtla-compiler` の example（TLA+ を IR v2 にコンパイルし、状態数の上限つきで検査する、この repository に commit しない一時の driver）で比べた probe。1 worker、user CPU、before / after を交互に 3 回、中央値。各入力で status・states・generated・work は両側で同じだった。測定の間の load は 1 分平均で 4〜23（別の作業が走っていた）。

  | 入力                                                                         |   状態 | before（秒） | after（秒） | after / before |
  | ---------------------------------------------------------------------------- | -----: | -----------: | ----------: | -------------: |
  | #165 の再現（`seq_sets`、complete）                                          | 10,201 |         3.99 |        3.83 |           0.96 |
  | Quint から生成した 6 つのモデルの 1 つ目（モデル A、状態数の上限で打ち切り） | 30,000 |        84.95 |       76.55 |           0.90 |

  モデル A の 3 回は、before が 87.8・85.0・83.1 秒、after が 76.6・79.1・75.8 秒。残りの 5 つのモデル（B〜F、同じ条件で状態数の上限を固定）の after / before は、1.017、1.002、0.96、0.996、0.962。B の 1.017 は、3 回の after のばらつき（29.5〜32.3 秒）の中にある。

  6 つのモデルは手元の project の Quint から生成したもので、入力を公開できない。再現の証拠には数えず、変更が効く入力の目安として扱う。#165 の再現の 4.0 秒は、#167 の後の値（#167 の前は 22 秒）。

## 決めること

### 1. 範囲

速さと単純さの順に並べる。

1. **`total` と `comparable` の先頭に `left == right` の判定を入れる（採る）。** 2 か所、各 3 行。下の「同値の理由」のとおり、どの引数でも返す値が変わらないので、値・エラー・work・結果の順序は変わらない。
2. **比較の結果を (左, 右) の組で覚える。** 違う参照どうしを繰り返し比べる場合も省ける。ただし表と無効化と保持する記憶が要る。1 は同じ参照の下りを省くので、組の memo が上乗せで省くのは、違う参照どうしの繰り返しだけで、その大きさは測っていない。採らない。
3. **`total` の順序を intern の番号に基づく順序に置き換える。** 集合の昇順（TLC の順）が変わる。採らない。

### 2. 同値の理由

- `Scalar` は `Bool` / `Int` / `Ref(u32)` の derive された `PartialEq`。`left == right` のとき、`Bool`・`Int` は値が同じで、`Ref` は同じ arena では同じ添字が同じ cell を指す（`cell` は添字から 1 つの cell を返す）。別の arena の `Ref` どうしは比べない。fork した worker が作る cell は、その worker の arena の中でだけ比べ、merge で親へ `remap` した後に親が比べる。
- **`total(x, x)` は `Equal`。** rank は同じ。`Bool`・`Int` の `cmp` は `Equal`。文字列と model value は同じ cell の内容どうしの `cmp` で `Equal`。集合は長さが同じで、`compare_lists` が各要素の `total(e, e)` を比べる。関数は大きさが同じで、各 key と値の `total` が `Equal`。入れ子（深さは 64 以下）に対する帰納で `Equal`。cell を引けない `Ref` は両側とも `Err` で、`_ => Equal` の腕に入る。
- **`comparable(x, x)` は `Ok`。** `Int` / `Int` と `Bool` / `Bool` は `Ok`。model value の cell を含む組も `Ok`。それ以外は rank が同じなので `Incomparable TLA values` にならない。集合と関数は子について `comparable(e, e)?` を呼び、帰納で `Ok`。`total(e, e)` が `Equal` なので `break` せず最後まで走り、`Ok(())`。その他の cell は `_ => {}` の後に `Ok(())`。
- したがって、早期判定は `total` と `comparable` の関数としての値を変えない。`ordered` の整列結果・`dedup`・隣接検査、`search` の左右の選択、誤りの文言とそれが起きる順序は変わらない。変わるのは、1 回の呼び出しが下る子の数だけである。
- hash-consing は同値の理由には要らない（同じ添字は同じ cell）。早期判定が効く条件が、内容が同じなら参照が同じことである。`insert` は cell を作る前に `find`（base の連鎖を含む）を呼び、`insert_new` のほかの呼び出し元（`string_ref` は `find_string`、`replace` は `find_updated`）も自分で探してから作る。`merge` は `insert` を通る。同じ arena では、内容が等しい値は同じ参照になる。
- `total`・`comparable` は `&self` で、`consume`・`tick` を呼ばない（`equal` も同じ）。早期判定は work を足しも省きもしない。評価の `tick` の位置と回数、`set`・`function` の確保の課金は変わらない。変わった work は、この plan に書いていない変更なので、失敗として扱い、理由なく受理しない。

### 3. 他の変更との関係

- [#158](https://github.com/mizchi/idealis/issues/158)（`equal` の走査を work に数える）は、`equal` に `&mut self` を取らせ、集合と関数の子を走査する前に幅を数える提案で、同一参照と scalar の早期判定は残すとしている。この変更は `equal` に触れず、今の `total`・`comparable` は課金しないので、work は変わらない。#158 を `total`・`comparable` の走査にも広げる場合は、`equal` と同じく、同一参照の判定を課金の前に置く（走査を省くので課金しない）。そうすれば、同じ参照を共有する値の比較は、#158 の後も共有の子の幅に依らない。`equal` が `&mut self` になると `contains`・`search` も変わりうるが、この変更の行（`total`・`comparable` の先頭）とは重ならない。#167 の二分探索の probe で `equal` だけが課金し `total` が課金しない形になる点は、#158 側で決める。
- #161 は `safety_values.rs` の `Arena` に `function_heads` の欄を足す（構造体と `new` の 2 行）。#174 は `safety_values.rs` に触れない。この変更の `safety_values.rs` の差分は `total` と `comparable` の先頭、テスト用の計数器の module で、重ならない。テストは新しい file に置き、#174 が変える `safety_set_operator_tests.rs` には触れない。

### 4. テストの形

比べる候補の数を数える #167 の `candidates` と同じ形の、`#[cfg(test)]` の計数器を足す。`total` と `comparable` の入口でそれぞれ 1 回数える。通常のビルドでは何もしない関数に置き換わる。

Criterion に新しいセルを足す案もある。計数器のテストを選ぶ理由は次のとおり。

- 変更の観測できる効果は、値・work・エラーが同じままの、比較の回数である。回数は決定的で、host の load に依らず、基準では意図した理由（共有の子を下る）で失敗し、変更後に通る。時間は #165 の再現で数 %、共有の子が幅広い入力で 1 割程度で、揺れと同じ桁であり、Red にも Green にもならない。
- 先例は、#167（plan 0138）が候補の数の Red テストを置き、Criterion は既存の 14 関数で後退がないことを見るだけにした形である。新しいセルは入力の file と凍結の手順の追加を伴い、この変更の大きさに見合わない。

Criterion は既存の関数で、後退がないことを見る（下の「Criterion」）。

## 証拠

### 比較の回数（Red → Green）

`crates/rtlc/src/safety_comparison_tests.rs`。`rows(width)` は `<<i, i + 1>>` の `width` 個の集合（幅 `width` の共有の子）、`tail(width, n)` は `<<rows(width), n>>`。計数は入口の呼び出し回数で、再帰の呼び出しを含む。基準の値は、テストを書いた後に基準の木で数えた（Red の出力と同じ）。幅 1,024 の値は、幅 16 の値と、幅に比例する構造から数えた（2 つ目の表明は幅 16 で先に失敗するので、Red の出力には幅 16 だけが出る）。

| テスト                                                                                 | 表明                                                                                                              |                                基準（幅 16 / 1,024） | 変更後 |
| -------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------: | -----: |
| `total_of_two_tuples_sharing_a_wide_component_visits_five_values`                      | `total(tail(w, 1), tail(w, 2))` が `Less` で、`total` の呼び出しが 5 回、`comparable` は 0 回                     |                                           85 / 5,125 |      5 |
| `comparable_of_two_tuples_sharing_a_wide_component_visits_a_constant_number_of_values` | `comparable(tail(w, 1), tail(w, 2))` が `Ok` で、呼び出しが `total` 4 回・`comparable` 5 回                       |     `total` 228 と `comparable` 85 / 14,340 と 5,125 | 4 と 5 |
| `building_a_set_of_tuples_sharing_a_wide_component_costs_the_same_at_any_width`        | 8 要素の逆順の `set` で、幅 16 と 1,024 の `total` と `comparable` の呼び出し回数が等しい                         | 幅 16 が 3,976 と 595、幅 1,024 が 243,880 と 35,875 | 等しい |
| `searching_tuples_sharing_a_wide_component_costs_the_same_at_any_width`                | 63 要素の集合で、見つかる値（40）と見つからない値（41）の `contains` の `total` の回数が、幅 16 と 1,024 で等しい |     40 の `total` が幅 16 で 255、幅 1,024 で 15,375 | 等しい |

Red は、意図した理由（呼び出し回数の表明）で失敗しなければならない。構文・型・panic・値の表明の失敗は Red に数えない。回数の表明は、返り値の表明の後に置き、返り値が基準で同じことを先に示す。

対照（基準でも緑。早期判定が値を変えないことと、共有の子の後の差を見逃さないことを固定する）:

- `an_identical_value_is_equal_and_comparable_to_itself`: 整数・真偽・文字列・空集合・幅広い集合・tuple・集合の集合・record・model value のそれぞれで、`total(x, x)` が `Equal`、`comparable(x, x)` が `Ok`。
- `a_difference_after_a_shared_component_is_still_ordered_and_refused`: 共有の子の後の欄が違うとき、`total` の左右の向きが共有の子の後の欄で決まり、`comparable` と `set` と `contains` は、共有の子の後の欄の rank の違いを今と同じ `Incomparable TLA values` で拒否する。共有の子そのものが違う（別の参照）ときの `total` は、子どうしの `total` と同じ向きになる。
- #167 の `lookups_in_*_match_the_linear_scan` の 3 件（集合の全部分集合と全値の組の応答が線形の参照と同じで、応答の件数を固定している）と `set_operators_charge_the_same_work_as_before`（work の値）は、変更しないまま緑であること。

部分適用の対照: `total` だけ、`comparable` だけに早期判定を入れた木で流し、上の 4 件のうち対応するテストだけが緑になることを見る（回数の表明が、それぞれの関数の早期判定を別々に固定していることの確認）。

人工故障は置かない。早期判定は条件を持たない 1 つの等号で、返す値は元の関数と同じなので、検出する対象は「早期判定が無いこと」（Red）と「早期判定が共有の子の後の差を隠すこと」（対照 2 件）に尽きる。

### 時間と TLC との一致

- #165 の再現（`evals/experiments/set-operators/measure.ts`、before と after の release の `idealis-core` を渡す。`cap`・`cup`・`eq`・`full` の 4 変種）で、before・after を交互に 3 回、user CPU と状態・generated・work を比べる。
- 状態 10,201・生成 20,201 と、変種ごとの work（`full` は 97,505,757）は両側で同じでなければならない。違えば止めて原因を調べる。
- 採用条件は、probe を見た後に置いた（上の「観測」）。正式な測定は新しい run の ID で取り直す。(a) 状態・生成・work・status が両側で同じ。(b) 変種ごとの after / before の中央値が 1.05 を超えない（早期判定は比較の入口に 1 回の等号を足すだけなので、これを超えたら理由を調べ、早期判定の位置か条件を見直す）。高速化の大きさは条件にしない。入力の共有構造に依るので、測った値をそのまま記録する（probe の再現は 0.96）。
- 手元の project の 6 つのモデルは公開できないので、(a)・(b) の証拠に数えない。上の probe を、測った値と条件のまま記録する。

### Criterion

plan 0138 と同じ手順（入力 `crates/rtlc/src/bench-fixtures.json`、20 samples、warmup 0.5 秒、measurement 1 秒、before / after / after / before、元の 14 関数）で測る。既存の関数に、10% を超える後退を許さない（3 回のうち 2 回で超えたら後退と数える）。後退が出たら、原因を調べてその場所だけを元に戻し、記録する。`crates/rtla-compiler/benches/quint_generated.rs`（公開の Quint 由来のケース、`tests/quint-generated.json`）も同じ手順で比べる。ケースごとの states・generated・work の表明は変えず、同じ規則で後退を見る。

## 検査

`cargo fmt --check`、`cargo clippy --all-targets --locked -- -D warnings`、`cargo test --locked`（rtlc と rtla-compiler）、`just rtlc-test`、`compiler-test`、`portable-test`、`safety-test`、`wasm-test`、`check`、`support-check`、`evaluate`、`replay-evaluation`。実験の記録は run の ID を新しくして残し、上書きしない。

## 範囲外

`equal` の課金（#158）、`contains` の model value のある arena での高速化（#167 の残り）、組の memo。

## 計画の変更

この計画の条件を変えるときは、末尾に日付つきの節を追記する。上の本文は編集しない。

## 追記 2026-12-02: 部分適用の対照の結果

実装の後、条件（設計、変えないもの、検査）は変えずに、「部分適用の対照」の予測を直す。

1. **予測の誤り。** plan は、`total` だけ・`comparable` だけに早期判定を入れた木で、対応するテストだけが緑になると書いた。`comparable` は共有の子の `total` も呼ぶので、`comparable` だけの木では 4 件すべてが赤のままだった（`comparable` の回数は 5 に下がるが `total` が 84 のまま）。`total` だけの木では `total` の単独のテストと `contains` のテストが緑になり、`comparable` のテストと集合の構築のテストが赤だった。どちらの関数も、外すと回数の表明のどれかが赤になる点は予測のとおり。結果は [0142-green](../runs/0142-green/README.md)。
2. **probe の after の木。** probe の after は、実装の木からテスト用の計数器だけを除いた木（通常の build では計数器は何もしない関数に置き換わる）で測った。[0142-probe](../runs/0142-probe/README.md)。

## 追記 2026-12-02: Criterion の後退と、直した 2 か所

Criterion（[0142-kernel](../runs/0142-kernel/README.md)）で、`values/intern-existing-functions` と `values/intern-new-functions` が、最初の版で 3 回とも基準の 1.14 倍を超えた（plan の 10% の規則）。規則に従って原因を調べ、その場所だけを直した。条件（設計の「同値の理由」、変えないもの、採用条件、規則）は変えていない。

1. **原因は 2 つ。** (a) 早期判定を `total` の先頭に置くと、整数どうしの比較にも比較が 1 回増える（計数器を外した最初の版で 1.05 前後）。(b) cargo は bench の target を `cfg(test)` で build するので、テスト用の計数器が bench の binary で動き、呼び出しごとに thread-local の加算が入る（早期判定のない対照で 1.06〜1.13）。計数器は release の library には入らない。同じ source を別の作業ディレクトリで build した対照は 1.0 付近で、ディレクトリは原因ではない。
2. **直した 2 か所。** 早期判定を、`total` の `Ref` どうしの腕と、`comparable` の `Int` / `Int`・`Bool` / `Bool` の経路の後ろへ移した。計数器とそのテストを `all(test, debug_assertions)` にして、bench の binary から外した（テストは既定の debug で動く）。「テストの形」の「通常のビルドでは何もしない関数に置き換わる」は、「debug assertions のないビルドでは呼び出しがない」に変わった。`total` の早期判定は `rank` の比較の後に移ったので、同じ参照でも `rank` の 2 回の cell の参照は残る。
3. **結果。** 14 関数の after / before は 0.924〜1.051（3 回のうち 2 回で 10% を超えるセルはない）。`cargo test`・clippy・fmt と、`just` の検査（[0142-checks](../runs/0142-checks/README.md)）は最後の commit で通った。呼び出し回数のテスト 4 件と対照 2 件は、最後の commit でも同じ回数で通った（[0142-green](../runs/0142-green/README.md)）。
4. **時間の読み直し。** 最初の probe の 0.90（モデル A）は、load が 4〜23 の中で、最初の版を測った値だった。直した版を load 1.7〜3.1 で測り直すと 0.997 で、基準・最初の版・直した版を同じ作業ディレクトリで並べた測定でも 6% 以内に収まった（[0142-probe-final](../runs/0142-probe-final/README.md)）。#165 の再現は release の `idealis-core` の `measure.ts` で、変種ごとの after / before が 0.960〜1.038、状態・生成・work・status は同じだった（[0142-time](../runs/0142-time/README.md)）。採用条件（a）（b）は満たした。高速化は条件にしておらず、user CPU が下がったとは言えない。この変更の効果は、共有の子を持つ値の比較が子の幅に依らない呼び出し回数になることである。
5. **TLC。** 「時間と TLC との一致」の TLC（java）の測定は流していない。
