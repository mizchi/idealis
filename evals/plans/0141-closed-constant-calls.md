# 0141: 閉じた引数なし定義の記録を、呼び出し側の frame によらず使う

[#168](https://github.com/mizchi/idealis/issues/168)の計画。[#126](https://github.com/mizchi/idealis/issues/126)の [plan 0136](0136-let-values.md) の候補 7（capture のない引数なしの呼び出し）のうち、閉じた定義だけを扱う。状態を読む capture のない定義（候補 9）は扱わない。基準は 50c703bae（origin/main、#162・#172・#173 の後）。

これまでの経緯は次のとおり。

- [#156](https://github.com/mizchi/idealis/pull/156)（[plan 0134](0134-nullary-constant-calls.md)）は、閉じた引数なしの定義の小さい成功値を `Arena` に記録した。ただし、呼び出し側の frame が引数も capture も持たないとき（`CallFrame(None)`）だけ使う。
- [#162](https://github.com/mizchi/idealis/pull/162)（plan 0136）は capture を持つ引数なしの LET を記録した。capture のない呼び出しを、引数か capture を持つ frame の中で記録する形は、v2 の golden の work を説明なしに変えうるので候補 7 として外した。
- open の [#161](https://github.com/mizchi/idealis/pull/161)（plan 0135）は、同じ閉じた定義を関数位置で参照するときの頭を、呼び出し側の frame を問わず記録する。
- open の [#174](https://github.com/mizchi/idealis/pull/174)（plan 0140）は、引数の式と遅延関数の body を借用にする。値・work・エラーは変えない。

この iteration では rtlc の v2 の評価だけを変える。IR・wire・`contracts.ts`・両 frontend・v1・関数位置・membership の用途・LET の行・引数の記録は変えない。#161・#174 の上には重ねず、main から分ける（「他の PR との関係」）。

## 改訂

r4（2026-12-02）: 時間を測らない検査（[0141-checks](../runs/0141-checks/README.md)）の後の改訂。設計・予測・計測の手順は変えていない。

1. **r2 の 4 の値の訂正。** 引数を持つ operator と LET の形の基準の差は 16R ではなく 16R + 1 だった（R = 1・2・8・32 で 17・33・129・513、[0141-red](../runs/0141-red/README.md)）。参照の数に依らない 1 回だけの差で、r2 の 1 の判定（一次式）には影響しない。
2. **stack の kind の境界のテスト。** r3 の 6 で後に回した `closed-operator`（125 段）と `closed-alternating`（84 段）の境界を before と after で測り、同じだったので `evaluation_stack.rs` の境界のテストにした（[0141-stack](../runs/0141-stack/README.md)）。

r3（2026-12-02）: rtlc と rtla-compiler の Green の後、TS・Wasm・ブラウザの経路を流す前の改訂。TS・Wasm・Go・ブラウザのテストと計測はまだ流していない。

1. **TS・Wasm・ブラウザの golden を、Rust の経路で確かめた恒等式から導いた。** どれも「状態を読まない invariant の 2 回目の評価で、閉じた名前付きの invariant の根の呼び出しが hit になる」形で、基準の work から hit が省く c − 1 を引いた。
   - `tests/call-by-need/contract-test.ts` の sharing-work: 2D + 8 → 2D + 7。Rust の `sharing_work_chains_add_two_work_per_level` で、各段の基準と記録の模擬（下の 3）の差が 1。
   - `tests/tlc-differential/operator-sharing-test.ts` の sharing-work-60: 128 → 127。同じ。
   - `tests/tlc-differential/operator-sharing-limits-test.ts` の転送の program: work 12 → 9。Rust の `forwarding_4096_arguments_through_3_levels_completes_within_256_mib` と同じ IR で、省いた work が 3。
   - `tests/portable-browser-entry.ts`・`tests/portable.browser.spec.ts`・`tests/wasm-host/contract.ts` の `sharing(60, true)`: 完了に要る work が 128 → 127 になり、maxWork 127 では complete になる。予算を 126 にし、bounded/work の work を 126 にした。同じ入力を Rust の経路で流し、基準 128、省いた work 1、after 127 を確かめた。
   - `fixtures/set-operators/cases.json` の 9 件（`cap_model_int`・`cap_empty`・`diff_model_int`・`diff_empty_left`・`sub_empty_left`・`cup_model_int`・`cup_tup_ok`・`mv_tuple_hit`・`mv_typed_tuple_hit`）の `rust-v2`: 16→13、10→9、17→13、10→9、10→9、16→13、26→19、16→13、16→13。省いた work はそれぞれ 3・1・4・1・1・3・7・3・3。`ts-v2` は、基準で `rust-v2` と同じ応答だった 4 件（`cap_empty`・`diff_empty_left`・`sub_empty_left`・`cup_tup_ok`）だけを同じ値にした。残る 5 件の `ts-v2` は TS frontend の compile の拒否で、変わらない。
   - TS frontend の経路の値は、基準で Rust frontend と同じ応答だった入力について、同じ IR の形なら同じ work を省くという仮定で導いた。TS の経路を流すまで確かめていない。
2. **fixture の他の入力は変わらない。** `fixtures/nesting-chains/cases.json`・`cases-0075.json`・`fixtures/call-by-need/cases-0121.json`・`fixtures/call-depth/cases-0119.json`・`cases-0120.json`・`fixtures/set-operators/cases.json` の 539 入力を Rust frontend の v2 で基準と after に流し（bounds は TS の契約テストと同じ maxDepth 100・maxStates 1000・maxWork 1,000,000）、応答が変わったのは上の 9 件だけだった。
3. **恒等式の確かめ方。** 基準の評価器に、新しい表の動きを模擬する計数器（commit しない）を入れた。閉じた定義の要求ごとに、新しい表なら hit になる要求では、基準がその要求に払った work − 1 を足す。1 回の検査ごとに「基準の work − 足した値」と after の work を比べた。rtlc と rtla-compiler の全テストの 7,711 回の検査と、上の 540 入力で一致した。一致しなかったのは、並列の予算の切れ目が実行ごとに変わるテスト（`wide_batches_keep_budget_cuts_and_action_constraint_errors`）、並行に呼ぶテストの出力の順（`concurrent_callers_share_only_immutable_preparation`、多重集合としては一致）、基準で bounded/work だった sharing-work の予算の境界の 6 セル（after では complete）だけ。位置の規則の commit について、記録が覆わない位置での評価し直しを数えると、全テストで 0 回だった（既存のテストの work は条件を外した commit と同じ）。
4. **TS の契約テストの形。** `closedCells`（operator・action の根・LET・状態をまたぐ形）は、各経路で双子との差が正で数に依らないことと、同じ frontend の Wasm と native が同じ work であることを確かめる。TS frontend と Rust frontend の work が等しいことは求めない（この入力で両 frontend の IR が同じ形かを確かめていないため）。名前付きの invariant の形は、どちらの経路でも基準から 1 回だけ評価になるので入れていない。
5. **Go の経路。** `evals/experiments/call-by-need/go-0141.ts` は `call-depth/go` の probe で `closedCells` を Wasm の core に流し、双子との差が数に依らないことを確かめる。
6. **stack の kind。** `closed-operator` と `closed-alternating` を `stack_programs` に足した。境界のテスト（`assert_boundary`）は、計測の段で基準と after の受理の上端を測ってから足す。
7. **他の crate。** rquint・idealis-model・idealis-connect のテストに、v2 の work の値を固定する assertion はない。小さい予算で complete や違反を求めるテストはあるが、work が減っても結果は変わらない。rquint（dev-dependency）と idealis-model は native の core の crate に依存するので、この段では流していない。

r2（2026-12-02）: 50c703bae で Red を流した後と、最初の Green の後の改訂。直したのはテストだけで、設計・予測・実装の範囲は変えていない。

1. **「毎回評価」の判定を一次式にした。** r1 は W(対象, R) − W(双子, R) = R × (W(対象, 1) − W(双子, 1)) を求めていた。`constants_in_a_recursive_component_are_evaluated_at_every_reference` は基準で 16R + 1 になり、参照の数に依らない 1 回だけの差（+1）で失敗した。参照ごとの評価とは関係がないので、差が R の一次式で、参照 1 つあたりの増分が正であることを求める形にした。「1 回だけ評価」は、差が正で、参照 1 つあたりの増分が 0 であること。基準でも、action の根の形と状態をまたぐ形は 8R + 1、8S + 1 で、同じ 1 回だけの差を持つ。
2. **`closed_reads` の invariant が状態を読むようにした。** 状態を読まない invariant は、1 状態の検査で 2 回評価される。r1 の「2 回目の参照は 1 work」はこの 2 回を数えておらず、引数も capture もない呼び出し側で基準でも 2 になり、意図しない理由で失敗した。`invariant_program` が `x = 0` との連言にして、invariant を 1 回だけ評価する。境界の組と再帰の底のテストは境界を探し直すので、期待値は変わらない。
3. **`closed_constants_at_the_invariant_root_are_evaluated_once` を対照に移した。** Rust frontend は名前付きの invariant を引数なしの定義にして呼ぶので、その本体は `CallFrame(None)` で走り、#156 の記録が基準でも効く。このテストは基準で通った。frame の外（`ctx.frame` が `None`）の invariant の位置は、frontend の入力からは作れないので、IR を直接組む `evaluation_stack.rs` の根の呼び出し側だけで確かめる。テストは `closed_constants_in_a_named_invariant_are_evaluated_once` に名前を変え、基準と after の両方で 1 回だけ評価する対照にした。
4. **Red の記録。** 意図した理由で失敗したもの: `call_by_need.rs`（rtla-compiler）の 6 件（引数を持つ operator 16R、action の根 8R + 1、LET 16R、状態をまたぐ 8S + 1、256 節 510R、unit variant が K に対して 56 ずつ増える）、`evaluation_stack.rs` の `closed_constants_are_reused_at_the_same_or_a_shallower_position`（引数を持つ呼び出し側で 2）、位置の規則の 2 件（境界の組は記録した位置の 1 段下で complete、再帰の底は complete）。対照はすべて基準で通った。
5. **最初の Green（条件を外した commit）で見つかったテストの欠陥。** 実装の後に流すと、次の 3 つがテストの側の誤りだった。直した後に基準で流し直し、Red の 6 件が意図した理由で失敗し、対照がすべて通ることを確かめた。
   - `closed_constants_of_two_hundred_fifty_six_nodes_are_evaluated_once` と 257 節の対照は `Big == 1..255` / `1..256` を使っていた。Rust frontend は区間の定義を束縛を持つ `map-set` にし、基準ではこの定義は閉じていない（`Bound` が `contextual` になる）。256 節のテストは実装の後も通らず、257 節の対照は大きさの上限を確かめていなかった。どちらも 255 要素・256 要素の集合の literal にした。基準で 256 節のテストは差 510R で失敗し、257 節の対照は通る。
   - `closed_sets_in_membership_descriptors_are_evaluated_at_every_reference` は、閉じた集合と状態を読む双子を比べていた。基準の membership の経路は閉じた集合を cache するので（参照 1 つあたり 4 work）、双子との差はその cache を測っていた。実装の後は、閉じた方だけ名前付きの invariant 全体が閉じた定義になり、根の hit で差が負になった。invariant が `x` を読む形にし、基準の応答（work 19・23・47・143）をそのまま固定する `closed_sets_in_membership_descriptors_keep_their_work` にした。
   - 関数位置の対照も、invariant が `x` を読む形にした。閉じた方だけ名前付きの invariant が閉じた定義になると、実装の後にその根の hit が差に入るため。
6. **変わる golden の形。** 状態を読まない invariant は 1 状態の検査で 2 回評価される。名前付きの invariant は引数なしの定義の根の呼び出しになるので、その定義が閉じていれば、2 回目の評価は根の hit（1 work）になる。既存のテストで期待値が変わったものは、この形と、根の文脈で評価される引数の中の閉じた定義だけだった（iteration に一覧を書く）。

## 観測

issue の再現（`repro_const_op`、N = 30,000、K = 100、`INIT Init` / `NEXT Next` / `INVARIANT Inv`、IR v2、1 worker）。issue の値は af420a4de に #161・#162 を合わせた build のもので、この計画の基準ではまだ測っていない。

| 入力                        |                     idealis |            条件を外した試作 | TLC 1.7.4 |
| --------------------------- | --------------------------: | --------------------------: | --------: |
| `v = A`（定数を参照）       | 7.35 秒（work 1.74 × 10^8） | 2.70 秒（work 1.19 × 10^8） |   2.19 秒 |
| 対照：`VariantTag(v) = "A"` | 2.93 秒（work 9.28 × 10^7） |                     2.86 秒 |   3.07 秒 |

状態 120,001・生成 479,989 はすべて同じ。`A == Variant("A", [tag |-> "UNIT"])` は Rust frontend で `function`（定義域 `{"A"}`、本体は record）になり、`Literal` でも `Data` でもない。`Score(v, i)` の中の `A` は引数を持つ frame から、`Init` と `Next` の `A`〜`D` は frame の外から呼ばれるので、どれも #156 の記録を使わない。

参照の数を数えると、`Score` の中が K × (1 + 30,000 × (1 + 2 + 3 + 4)) = 30,000,100 回、`Next` の中が 119,997 × 4 = 479,988 回、`Init` の中が 1 回になる（IF の連鎖は最初に真になった条件で止まる）。

## 原因

`crates/rtlc/src/safety_expressions.rs` 1384〜1395 行（`eval_nonleaf` の `Call` の腕）は、次の条件のときだけ `eval_closed_nullary_call`（1405〜1436 行）へ進む。

```rust
arguments.is_empty() && captures.is_empty() && ctx.reuse && !ctx.prime
    && ctx.frame.is_some_and(|frame| frame.0.is_none())
```

1392 行の最後の条件は、次の 2 つの場合に偽になる。

- `ctx.frame` が `None`: 評価の根。`EvalContext::new` で始まる評価（Init と Next の branch、invariant、constraint、action property と action constraint、assumption、temporal の lowering の束縛の定義域）はすべてここに当たる。
- 呼び出し側の frame が引数か capture を持つ（`CallFrame(Some(_))`）: 引数を持つ operator と action の定義の本体、capture を持つ LET の本体、引数を持つ `Frame` の本体。

閉じた定義の値は呼び出し側の frame に依らないので、この条件は健全性のためではない。plan 0136 の改訂 r2 の 6 が、golden の work を説明なしに変えないために置いた範囲の制限である。

## 候補

速さと簡単さの順に並べる。どれも、評価順・短絡・要求ごとの `consume(1)`・値の同一性を変えないことを前提にする。

1. **（採る）1392 行の条件を外す（A）。** 記録の表・課金・対象の定義は #156 のまま、呼び出し側の frame を問わず使う。影響範囲は `eval_nonleaf` の 1 行と、work が変わるテストの期待値。
2. **（採る、別の commit）位置の規則。** 記録に、それを作った評価の位置（入れ子の深さ・転送を含む深さ・再帰の経路か）を持たせ、記録の位置より深くない要求だけを hit にする（「健全性」の 3）。この commit だけを外すと 3 の形になる。
3. **（採らない。2 の commit を外したときの形）位置の規則なし。** #136・#156・#162 と同じく、hit は本体の深さの検査を省く。引数を持つ frame と根でも、評価すると入れ子の上限に当たる位置で hit が成功に変わりうる。
4. **（採らない）検査の始めに閉じた定義をすべて評価する（TLC の `SpecProcessor.processConstantDefns`）。** 参照しない定義の評価エラーが出るようになり、エラーの時点が変わる。最初の参照で評価する記録と、評価の回数は同じになる。
5. **（後退したときの代わり）定義の ID で引く表（B）。** `HashMap<usize, _>` の代わりに、`Arena` ごとに定義の数の `Vec` を持ち、対象かどうかも最初の要求で 1 回だけ決めて入れる（未確認・対象外・記録）。hit で hash を計算せず、対象外の定義（状態を読むもの）の要求で `is_closed_definition` を毎回たどらない。下の「Criterion」の条件のどちらかに当たったときだけ切り替える。
   - Criterion の `v2-closed-state`（対象外の定義を引数のある frame から参照する）か既存のセルが、3 回のうち 2 回で after / before 1.10 を超える。
   - A の後の再現の profile で、`HashMap::get` と `is_closed_definition` の自己時間の合計が user CPU の 10% を超える。
6. **（この iteration の対象外、issue にしない）worker から base の表を読む。** 並列の検査で、worker の `Arena` が base の記録を読めば、chunk ごとの miss がなくなる。base の値は worker の中でも有効（worker の値は `offset` から始まる）。並列の測定で chunk ごとの miss が効くと分かったときだけ issue にする（「残る候補」）。

## 対象

次をすべて満たす要求を対象にする。1 つ目の群の最後の項だけが変わる。

- 呼び出し: 値の用途（`Expression::eval`）。membership の用途（`MembershipSet::eval`）、関数位置（`eval_function`）、selector fold の routed call（`eval_route`）は対象外のまま。引数も capture もない。`ctx.reuse` が真（ENABLED の branch と subscript、temporal の atom では偽）で、`ctx.prime` が偽。呼び出し側の frame は問わない（根、`CallFrame(None)`、引数か capture を持つ frame）。
- 定義: 非再帰（明示 recursive の強連結成分に入らない）、body の種類が expression、body が `Literal` でも `Data` でもない（その評価は call entry の 1 work だけで、記録しても work は変わらない）、`Metadata::is_closed_definition`（状態と次状態を読まない、prime・ENABLED・不一致の CASE を含まない、parameter・capture・外の束縛・`@` を読まない）。
- 値: 評価が成功し、次状態を読まず、節の数が 256 以下（`MEMO_NODE_LIMIT`。理由は plan 0121 と同じ）。

main では、自分の中で束縛を持つ定義（`Bound` が `contextual` になる）も閉じていない。#161 はこれを `lexical` に分けて閉じた定義に入れる。

## 記録の場所と寿命

- 表は `Arena` ごとに 1 つで、key は定義の ID（今の `nullary_values`）。新しい持ち主も大域の状態も作らない。
- 逐次の検査: `check` ごとに 1 つの `Arena`（`safety.rs` 343 行）なので、記録は検査の間、すべての状態・Init・Next・invariant・constraint・action property・assumption・temporal の lowering で使われる。準備済みの program も要求ごとに新しい `Arena` を作るので、要求の work はその要求だけで決まる。
- 並列の検査: base の `Arena` が Init と invariant を評価し、層をまたいで記録を持つ。worker の chunk ごとの `Arena`（`Arena::fork`）は空の表で始まり、worker とともに捨てられる。`ValueDelta` に入らず、merge もしない。worker は base を共有の借用で持つので、base の表に書けない。
- 表は `get` と `insert` だけで使い、走査しない。hash の順は native・Wasm・Go のどの結果にも出ない。

## 健全性

1. **無効にする必要がない。** 閉じた定義の値は、1 つの検査の中で変わるものに依らない。状態と次状態、parameter・capture・外の束縛・`@` を読まず、定義の表と metadata は評価の前に決まり（`safety.rs` 344・345 行）、`Arena` の寿命の間借用される。検査の中で `Arena` の節は追加だけで、切り詰めも詰め直しもないので、記録した `Scalar` は同じ値を指し続ける。値は intern されるので、同じ `Arena` で本体を評価し直すと同じ `Scalar` が返り、新しい節は増えない。したがって、節の列・値の同一性・状態の重複の判定・TLC の順の集合は記録で変わらない。守る前提: 評価を始めた後の `Arena` に別の定義の表を入れない。記録は `Arena` ごとの番地なので、`ValueRemap` を通さずに別の `Arena` へ移さない。
2. **エラー。** エラーは記録しない。失敗した評価は表をそのままにし、今と同じエラーを返す。閉じた本体の成功と失敗は、呼び出し側に依らない。例外は work の予算（この変更の目的）と入れ子の上限で、後者は 3 で扱う。エラーを捕まえて評価を続ける場所（`temporal.rs` 1025〜1037 行、`fairness.rs` の `constant`）が評価するのは atom で、`reuse` が偽なので表を読みも書きもしない。参照しない定義は今と同じく評価せず、そのエラーも出ない。
3. **深さ（位置の規則、別の commit）。** hit は本体の深さの検査を省く。本体の中の検査は、非再帰の経路では `evaluation_depth >= 256`（`protocol`、`Safety evaluation nesting exceeds 256`）、再帰の経路では `evaluation_depth + forwarded >= 128`（`evaluation-budget`、bounded/evaluation）で拒否する。記録に、それを作った呼び出しの位置（`descend` の後の `evaluation_depth`、`nesting_depth()`、`recursive`）を持たせ、次を満たす要求だけを hit にする。

   ```rust
   ctx.evaluation_depth <= record.depth
       && ctx.nesting_depth() <= record.nesting
       && (record.recursive || !ctx.recursive)
   ```

   満たさない要求は今と同じく評価し、成功したら記録をその位置で置き換える。本体の中のどの検査も、拒否の条件 `t >= 128 && (r || e >= 256)` は始めの e・t・r について単調で、閉じた本体の評価の経路と値は始めの位置に依らない。記録した位置で成功した本体は、それより深くない位置でも成功する。記録が覆わない位置は今と同じ評価と work になる。したがって、結果の違いは work だけになり、深さで拒否される要求は今と同じ時点・同じ code と文言で拒否される。
   - main との違いは 1 つある。引数も capture もない本体の中の呼び出し（#156 の範囲。閉じた定義の本体の中の、別の閉じた定義の呼び出しを含む）を、main は評価すると深すぎる位置でも記録から返せる。どちらの参照が先かで結果が変わる。規則の後は、その要求は新しく評価したときと同じく拒否される。#156 より前と同じ結果で、新しい失敗の種類ではない。
   - 再帰する operator: `F(n)` の最初の評価では、段ごとに位置が深くなるので段ごとに 1 回評価しうる。記録は最も深い段の位置で終わるので、後の状態ではすべての段が hit になる。
   - 費用: hit ごとに比較 3 つ、記録ごとに 6 byte。miss の費用は main を超えない。

4. **ENABLED・temporal・prime。** ENABLED の branch と subscript、temporal の atom は `reuse` が偽で、表を読みも書きもしない（今と同じ）。temporal の lowering は束縛の定義域を `reuse` が真・frame が `None` か temporal の frame で評価するので、表を使う。値は同じ。prime の中（`ctx.prime`）は対象外のまま。
5. **並列と fork。** worker の記録は worker の `Arena` の番地を持ち、base では有効でない。この変更は worker の表を worker の中に閉じる。将来 base の表を worker から読むときは worker から base の向きだけにし、記録を `ValueDelta` で運ぶときは `ValueRemap` を通す。並列の work は chunk の分け方に依る（`docs/rust-safety.md` 58 行のとおり、並列の work は逐次と同じとは限らない）。入力・予算・worker の数を決めれば同じ値になる。
6. **再帰。** 再帰する定義（明示 recursive の強連結成分）は今と同じく対象外。閉じた定義を再帰する operator の中から呼ぶ要求は対象で、深さは 3 の規則で扱う。

## work の課金

#136・#156 と同じ規則にする。

- hit: `arena.tick()` で 1 work。miss が本体の前に払う call entry の `consume(1)` と同じ。
- miss: 今と同じ評価で、同じ work（call entry の 1 と本体）。
- それ以外に課金を足しも省きもしない。

変わる golden の規則: 新しく記録が答える要求（`CallFrame(None)` の外の要求と、位置の規則が残す `CallFrame(None)` の hit）ごとに、work が c − 1 減る。c はその要求に main が払う work（call entry と本体）。status（bounded/work が後ろへずれるか complete になる場合を除く）・状態・生成・違反の名前と trace・エラーの code と文言・work 以外の coverage の値は変わらない。work は増えない。`CallFrame(None)` の外に対象の要求を持たない入力で golden が変わったら欠陥である。

構成した入力の恒等式: 変更の後は、対象の定義への 2 回目以降の参照は、`Literal` か `Data` の body の定義への参照と同じ work（call entry の 1）になる。したがって、対象の定義 C と、同じ形で body が `Literal` の双子について、W(C, R) − W(双子, R) は参照の数 R にも状態の数にも依らない。main では参照ごとに c − 1 増える。

既存の `let_controls_keep_their_work_and_responses` の `capture-less`（`Cl == 1 + 2`、work 16）は変わらない。`Cl` は `Op(n)` の中で記録されるが、`1 + 2` は work を課金しないので c = 1 で、hit は work を減らさない。plan 0136 はこの入力を「候補 7 を入れていない」対照に挙げたので、iteration の記録にこの理由を書く。

## 仮説と予測

after の評価を流す前に固定する。値は上の課金の規則と恒等式から導き、試作の出力を写さない。

- 再現（N = 30,000、K = 100）と 2 つの対照で、状態 120,001・生成 479,989 が before・after・TLC で同じ。
- 文字列の対照（`A == "A"` など。body は `Data`）で、after の work は before と同じ。
- W_after(variant) − W_after(文字列) が K ∈ {50, 100, 200}、N ∈ {10,000, 30,000} で同じ値になり、12 × (c_A − 1) 以下（定数 4 つ × 記録が覆わない位置 3 つまで。c_A は unit variant 1 つの評価の work）。before のこの差は K × N に比例して増える。
- issue の再現と `VariantTag` の対照の after の work は before より小さい。
- 時間は参考値で、判定に使わない。issue の値（before 7.35 秒、条件を外した試作 2.70 秒、TLC 2.19 秒）を並べて記録する。after が試作から大きく離れたら、候補 5 を決める前に profile を採る。
- 並列（2・4 worker）の再現で、状態・生成が逐次と同じ。work は記録する。
- 下の「テスト」の恒等式が成り立つ。

## テスト

テストを先に置き、50c703bae で意図した理由で失敗すること（Red）を記録する。対照は before でも通る。期待値は課金の規則と恒等式から決め、after の出力を写さない。

### Red（条件を外す commit）

`crates/rtla-compiler/tests/call_by_need.rs`（Rust frontend → rtlc）。`C == Cardinality({1, 2, 3, 4, 5, 6, 7, 8})`（c = 9）と双子 `C == 8` を同じ形のモジュールに置き、status・状態・生成が同じで、W(C, R) − W(双子, R) が正で R ∈ {1, 2, 8, 32} で同じ値であることを確かめる。main ではこの差は参照ごとに増える（状態を読まない invariant は 1 状態の検査で 2 回評価されるので、引数を持つ operator の形は 16R）。

| テスト                                                               | 形                                                                                   |
| -------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| `closed_constants_in_operators_with_arguments_are_evaluated_once`    | `F(v) == v + C`、`Inv == \A i \in 1..R : F(i) > 0`                                   |
| `closed_constants_at_the_action_root_are_evaluated_once`             | `Next == \E i \in 1..R : x' = x /\ i + C > 0`                                        |
| `closed_constants_in_let_bodies_with_captures_are_evaluated_once`    | `Inv == \A i \in 1..R : LET w == i + C IN w > 0`（capture だけを持つ frame）         |
| `closed_constants_are_evaluated_once_across_states`                  | operator の形で `Init == x \in 0..(S - 1)`、S ∈ {1, 4, 16}                           |
| `variant_constants_cost_what_string_constants_cost_per_reference`    | issue の再現の N = 3、K ∈ {2, 4, 8}。variant と文字列の差が K に依らない             |
| `closed_constants_of_two_hundred_fifty_six_nodes_are_evaluated_once` | 255 要素の集合の literal の `Big` と双子 `Big == {}`、`F(v) == v + Cardinality(Big)` |

`crates/rtlc/tests/evaluation_stack.rs`（IR を直接組む。`stack_programs::closed_reads`）。閉じた定義は `Neg` 220 段を 30 段ずつの定義の鎖にしたもの（値は 1）。呼び出し側は 3 種類（引数も capture もない定義、引数を持つ定義、invariant の根）。invariant は `x = 0` との連言で、1 状態の検査で 1 回だけ評価される。

- `closed_constants_are_reused_at_the_same_or_a_shallower_position`: 1 回目の参照を `Neg` 10 段の下に置き、2 回目を同じ深さか根の近くに置く。2 回目の work が 1。main では、引数を持つ定義と根の呼び出し側で 2（外側の定義の call entry と、内側の #156 の hit）なので失敗する。引数も capture もない呼び出し側は main でも 1。

### Red（位置の規則の commit）

この 2 つは規則の commit に入れる。規則の commit を外すときは一緒に外す。

- `a_closed_constant_recorded_at_the_deepest_accepted_position_is_refused_one_level_deeper`（境界の組）: 参照 1 つの program で、包む `Neg` の段数 b を、拒否される最初の値として探す（0〜40）。記録を作る参照を b − 1 に置くと、b − 1 の 2 回目は complete、b の 2 回目は `Safety evaluation nesting exceeds 256`。main では 3 種類の呼び出し側すべてで b の 2 回目が complete になる（記録から返す）ので失敗する。規則がないと after でも失敗する。
- `a_closed_constant_recorded_outside_recursion_is_refused_where_recursion_makes_it_too_deep`: 再帰する operator `R(n) == IF n = 0 THEN C = 1 ELSE R(n - 1)` の底で、`Neg` 100 段の閉じた定義を参照する。参照 1 つの program で、bounded/evaluation になる最初の段数 m を探し（1〜40）、根で先に `Neg` 40 段の下から同じ定義を参照した program の m の応答が、work を除いて同じであること、m − 1 では complete であることを確かめる。根の記録は再帰の参照より深い位置にあるので、規則の `recursive` の項だけが hit を止める。main では内側の定義が #156 で記録から返るので complete になり、失敗する。

### 対照（before と同じ応答）

`crates/rtla-compiler/tests/call_by_need.rs`。「毎回評価」は W(対象, R) − W(双子, R) が R の一次式で、参照 1 つあたりの増分が正であること、つまり参照ごとに本体を評価し直すこと。before と after の両方で成り立つ。

| テスト                                                                               | 確かめること                                                                                                                                     |
| ------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| `closed_constants_in_a_named_invariant_are_evaluated_once`                           | `Inv == \A i \in 1..R : i + C > 0`。名前付きの invariant の本体は `CallFrame(None)` で走るので、#156 の記録で基準でも 1 回だけ評価               |
| `state_reading_constants_are_evaluated_at_every_reference`                           | `C == Cardinality({1, ..., 7, x - x + 8})`（状態を読む）を Red の 3 つの形と名前付きの invariant で参照すると毎回評価                            |
| `state_reading_constants_keep_their_values_in_every_position`                        | `St == x + 1` を根と引数を持つ frame から読み、x が変わっても値が従う（`complete states=3 generated=4`）                                         |
| `closed_constants_under_a_prime_are_evaluated_at_every_reference`                    | `Next == x' = x /\ \A i \in 1..R : (i + C)' > 0` で毎回評価                                                                                      |
| `closed_constants_inside_enabled_are_evaluated_at_every_reference`                   | `Op(n) == ENABLED (x' = n + C)`、`Next == x' = x /\ \A i \in 1..R : Op(i)` で毎回評価                                                            |
| `closed_constants_in_temporal_atoms_are_evaluated_at_every_reference`                | `Prop == []<>(x >= 0 /\ \A i \in 1..R : i + C > 0)` で毎回評価                                                                                   |
| `closed_sets_in_membership_descriptors_keep_their_work`                              | `Inv == x = 0 /\ \A i \in 1..R : <<1>> \in Seq(S)`、`S == {1, ..., 8}` の応答が基準と同じ（work 19・23・47・143）                                |
| `closed_constants_of_two_hundred_fifty_seven_nodes_are_evaluated_at_every_reference` | 256 要素の集合の literal の `Big` を毎回評価                                                                                                     |
| `closed_constants_in_function_position_are_evaluated_at_every_reference`             | `G == [i \in 1..8 \|-> 0]` の `G[1]` と状態を読む双子の差が R の一次式（増分は 0 でもよい。#161 が入ると変わる。「他の PR との関係」）           |
| `v1_programs_evaluate_closed_constants_at_every_reference`                           | v1 の IR で operator の形が毎回評価                                                                                                              |
| `failing_closed_constants_fail_with_the_same_error_in_every_position`                | `Bad == CHOOSE i \in {} : TRUE` を引数を持つ frame・根・action の根から読むと、どれも `CHOOSE: no element of the domain satisfied the predicate` |
| `an_unreferenced_failing_closed_constant_changes_nothing`                            | 参照しない `Bad` を足しても応答（work を含む）が同じ                                                                                             |
| `parallel_workers_find_the_states_and_violations_of_the_serial_check`                | issue の再現の N = 3 と違反する変形で、2・4 worker の status・状態・生成・違反の名前と trace が逐次と同じ                                        |

`crates/rtlc/tests/call_by_need.rs`（IR を直接組む）。

- `constants_in_a_recursive_component_are_evaluated_at_every_reference`: 自分を呼ぶ（到達しない枝で）引数なしの定義を `recursive: true` にし、根から R 回参照すると毎回評価。

対照のどれかが 50c703bae で失敗したら、それはテストの欠陥として Red の段で直し、この計画の改訂に書く（membership の集合の cache や temporal の atom の分け方のように、基準の動きを読み違えている場合）。

### TS の契約テスト

`tests/call-by-need/contract-test.ts` と `evals/experiments/call-by-need/sources.ts` に、operator・action の根・LET・状態をまたぐ形を `closedCells` として足し、4 経路（TS / Rust の frontend × Wasm / native）の各経路で双子との差が数に依らないこと、同じ frontend の Wasm と native が同じ work であることを確かめる（r3 の 4）。基準では失敗する。Go の経路は `go-0141.ts` で同じ恒等式を確かめる。

### 期待値が変わる既存のテスト

試作（commit しない）に、`CallFrame(None)` の外の hit の回数と、hit ごとの c（同じ要求をもう一度評価し、work を戻して測る）を数える計数器を入れ、1 worker で次を基準と試作の両方で流す。`just rtlc-test`・`compiler-test`・`portable-test`・`safety-test`・`wasm-test`・`check` と、IR v2 を使う rquint・idealis-core・idealis-model のテスト。変わった期待値をすべて集め、機械的に次を確かめる。

- status（bounded/work が後ろへずれるか complete になる場合を除く）・状態・生成・違反・エラーの文言が同じ。
- work_after < work_before、work_before − work_after が計数器の Σ(c − 1) に等しい。
- Σ(c − 1) が 0 でない入力は、すべて変わった期待値に入っている。

変わったテストは、定義・呼び出し側の位置・参照の数を iteration に書く（0134・0136 と同じ）。

## 人工故障

Green の後に 1 つずつ植え、挙げたテストが検出することを記録する。

| 故障                                                    | 検出するテスト                                      |
| ------------------------------------------------------- | --------------------------------------------------- |
| F1 位置を比べずに hit にする                            | 境界の組                                            |
| F2 位置の規則の `recursive` の項を外す                  | 再帰の底の参照                                      |
| F3 位置を `descend` の前で採る（1 段ずれる）            | 境界の組（深い側）と、同じ位置の 2 回目の work が 1 |
| F4 `ctx.reuse` の条件を外す                             | ENABLED の対照                                      |
| F5 `!ctx.prime` の条件を外す                            | prime の対照                                        |
| F6 `is_closed_definition` を外す                        | 状態を読む定義の 2 つの対照                         |
| F7 `!definition.recursive` を外す                       | 再帰する強連結成分の対照                            |
| F8 257 節以上の値も記録する                             | 257 節の対照                                        |
| F9 hit を 0 work にする                                 | Red の恒等式                                        |
| F10 worker の記録を `ValueRemap` を通さずに base へ移す | 並列の対照                                          |

## 計測

### 再現

`evals/experiments/closed-constants/` に `repro_const_op.tla` と `.cfg`、`VariantTag` の対照、文字列の対照を置く。`time-0141.py` は `time-0140.py` と同じ形にする。release の `idealis-core`、JSONL の `check-tla`、IR v2、1 worker、bounds は `maxDepth 4294967295`・`maxStates 10000000`・`maxWork 9007199254740991`。before は基準、after は実装の木、TLC は repository で固定した jar（`-workers 1`）。各 3 回、回ごとに順を入れ替え、子 process の user CPU と経過時間、status・状態・生成・work、binary の sha256、load を記録する。K ∈ {50, 100, 200} と N ∈ {10,000, 30,000} の work の恒等式は 1 回ずつ流す。並列（2・4 worker）も 1 回ずつ流す。

### Criterion

plan 0121・0137 と同じ kernel の手順（20 samples、before / after / after / before、3 回、bench の binary を凍結、両方の木に同じ入力の file）。`bench-inputs-0141.py` が足すセル:

- `v2-closed-operator`: `C == Cardinality({1, ..., 16})`、`Op(n) == \A i \in 1..64 : i + C + n > 0`、`Inv == Op(x)`、`Init == x \in 0..255`。
- `v2-closed-root`: `Inv == \A i \in 1..64 : i + C > 0`。
- `v2-closed-state`: `v2-closed-operator` の `C` を状態を読む形にしたもの（対象外。条件を外した後の判定の費用を測る）。
- `v2-call-miss-state`: `v2-call-miss` の `Body` が状態を読む形。

測る前に置く予算: 既存のセル、`v2-closed-state`、`v2-call-miss-state` は 3 回のうち 2 回で after / before 1.10 以下。`v2-closed-*` は後退しないこと。`v2-call-miss` は `Body` が閉じていて根から呼ばれるので、after では 256 状態のうち 255 回が hit になり大きく速くなる。これは call の miss を測らなくなったセルとして記録し、後退とも改善とも数えない。

### stack と Wasm

`stack_programs` に `closed-operator`（引数を持つ定義の鎖の各段で閉じた定義を読む）と `closed-alternating`（閉じた定義と引数を持つ定義の呼び出しを交互に重ねる）を足す。受理する最大の大きさが before と同じで、最小の stack は 0136 と同じ条件（release 1,024 KiB 以下、debug 6,144 KiB 以下）に収まる。Wasm の上端（`wasm-ceiling-0121.ts`、node の 3 つの設定）は、受理の最大が境界と一致し、次の大きさが型付きの拒否で、`RuntimeError` と `RangeError` が 0 件。

## commit の構成と PR の本文

1. plan（この file）。
2. 条件を外す commit の Red のテストと対照（上の「Red（条件を外す commit）」「対照」と TS の契約テスト）。
3. 実装（1392 行の条件を外す）と、期待値が変わる既存のテスト。
4. 位置の規則と、その 2 つのテスト（境界の組と再帰の底）。docs の深さの段落もこの commit で書く。

PR の本文には、main との違いを 1 つだけ明記する。「引数も capture もない本体の中の呼び出しで、main が評価すると深すぎる位置でも記録から返していたものは、新しく評価したときと同じく拒否する」。4 の commit を外すと、この違いはなくなり、代わりに候補 3 の形（引数を持つ frame と根でも、深すぎる位置で hit が成功しうる）になる。

## 他の PR との関係

- #174: main から分け、重ねない。機能の依存はない（#174 は値・work・エラーを変えず、この計画は IR と frame の形を変えない）。#174 は `eval_nonleaf`（1357〜1361 行）・`eval_closed_nullary_call`（1406〜1410 行）・`eval_reference`（1438〜1442 行）の signature を書き換える。この計画は 1392 行と 1421〜1432 行だけを変え、1411〜1420 行と 1433〜1437 行に触れないので、どちらが先でも文字の衝突はない。新しく足す型と関数が `EvalContext<'_>` と `Arena` を書くなら、#174 の後は `EvalContext<'_, 'p>` と `Arena<'p>` にする。単体テストで `Arena` を作るときは、#174 の規則（式を `Arena` より先に作る）に合わせる。候補 5 は 1411〜1420 行を変えるので、#174 と機械的に衝突する。#174 は時間を変えるので、#174 が先に merge されたら Criterion と時間を rebase の後で測り直す（0136-merge-kernel と同じ）。
- #161: main から分け、重ねない。補い合う（#161 は関数位置、この計画は値の用途を、どちらも呼び出し側の frame を問わず記録する）。#161 の `lexical` の分割は `is_closed_definition` を広げるので、後から merge する側は「期待値が変わる既存のテスト」の手順を流し直し、関数位置の対照を基準に合わせ直す。2 つの表（`function_heads` と `nullary_values`）が同じ定義の同じ `Scalar` を持ちうるが、まとめるのは後の課題。文字の衝突は機械的に直す（`safety_values.rs` 80 行の隣の field、`docs/safety-ir-v2.md` 59 行の段落、`crates/rtlc/SUPPORT.md`、`evals/README.md` の索引、`evals/runs/ledger.jsonl`、`sources.ts` と `contract-test.ts`、`stack_programs/mod.rs` と `evaluation_stack.rs` の追記）。#161 の頭の再利用は、頭を返す最後の段の深さだけを検査する。この計画の位置の規則はそれより強い。
- #170: 時間だけに効く。時間と Criterion の比較は、両側を同じ allocator で測る。

## 検査

`cargo fmt --check`、idealis-core の clippy、`just rtlc-test`・`compiler-test`・`portable-test`・`safety-test`・`wasm-test`・`go-test`・`check`・`support-check`・`evaluate`・`replay-evaluation`。`packages/idealis/src` を変えないので `just mutation` は対象外とし、理由を記録する。`docs/safety-ir-v2.md`（59 行の記録の段落、67 行の検証範囲、118 行の深さの段落）、`crates/rtlc/SUPPORT.md` 29 行、`evals/README.md` の索引を更新する。

## 残る候補

- worker から base の表を読む（候補 6）。並列の測定で chunk ごとの miss が効くと分かったときだけ issue にする。
- 状態だけを読む capture のない定義を根で重ねる形（plan 0136 の候補 9）。
- `function_heads` と `nullary_values` をまとめる（#161 の後）。
