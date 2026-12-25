# rtlcの対応チェックリスト

チェック済みはコンパイル済みの有限検査IRに対する機能。TLA+ソースの受理とは区別する。未チェックは未対応または対象外で、実装予定を約束しない。

## 対応済み

- [x] IRのwire構造はSafetyProgramのformat/version/name/variablesと遷移・predicate・定義を持つ。maxDepth/maxStatesはu32、maxWorkはwireで1以上2^53 - 1以下（Rustではu64）、maxTemporalNodesはoptionalなu32。generatedとcoverageのattempts/enabled/generated/work/unattributedWorkもu64。SafetyResultはstatus/reason/states/generated/depth/work/violationを持つ。実行時の意味と拒否は検証器・探索部で扱う。

- [x] SafetyProgram::prepareが不変のprogram・静的検証metadata・Data索引を所有し、繰り返すcheckとcoverageへ再利用する。各探索のArena・visited・workは独立し、prepareで値やASSUMEを評価しない。[再利用の契約](../../docs/prepared-safety.md)を参照。
- [x] 固定TLCとtemporal helperの既知の1乖離を、TLC一致と区別して保存・検査する。[IR v2の範囲](../../docs/safety-ir-v2.md)を参照し、全TLA+互換とは扱わない。

- [x] v1のSYMMETRY・代表展開・並列展開・限定PORを共有IRと共存させる。v2のSYMMETRYは拒否し、frame/callで独立性を確認できないPORは通常探索へ戻す。
- [x] v2のsequence callbackでもframe-local slotと共有callを検証する。SelectSeq / SortSeq / Assertの深い子の破棄も有界に扱う。source loweringの対応とは区別する。
- [x] prepared定数はv2の共有定義・frameも走査する。深いaction frameの準備は明示stackで行い、上限超過をprotocolで拒否する。

- [x] SafetyProgramからsuccessorを生成し、BFSで状態を重複排除する。hash衝突時にも状態全体を比較する。具体グラフの reachable_graph は制約を適用した完全探索だけを返す。初期・後続状態の未代入時は branch 名と未代入変数を診断する。Value の Display と SafetyViolation::format_trace で変数名付きの反例を表示できる。
- [x] invariant・deadlock・初期state property・action property・定数ASSUMEの検査とsafety反例の復元。
- [x] `SafetyProgram::check_always_reachable` は、到達グラフを作り終えてから、渡された `Goal` ごとに、`condition` の番号の不変条件を満たす状態へ逆向きにたどり、行けない最も浅い状態までの経路と、`Goal` ごとの行けない状態の数と最も浅いものの深さを返す。深さが同じなら先の `Goal` を選ぶ。条件を評価できない状態は、行けるかもしれない状態に数える。`unless` の番号の不変条件があれば、それが成り立つ状態は行けなくても数えず、行けない状態でだけ評価する。上限で止まった探索では答えない。Idealis の `always reachable`（#441）と、その `unless`（#442）、引数（#443、#448）に使う。[回帰試験](tests/always_reachable.rs)
- [x] 対応するtemporal formula、stuttering、WF/SFとlasso反例。safetyと異なり最短lassoは保証しない。
- [x] `[]<> P` の `P` が原子条件または二つの原子条件の選言なら、各辺で条件を記録し、循環内で成立する辺の有無を検査する。[循環の試験](tests/temporal_sets.rs) · [配信の公平性の比較](../idealis-check/tests/witness.rs)。
- [x] signed 32-bit整数、Bool、文字列、有限集合・有限関数。recordとsequenceも有限関数として等価性を判定する。
- [x] IRの算術・集合・関数・record・sequence操作、有限量化、EXCEPTと@、foldの評価。
- [x] 同じフィールド名集合を持つrecordを集合にまとめるときは、対応する列の値の種類を確認する。TLCのフィールド比較順で先に比較されうる異種の値を拒否する。model valueと入れ子の比較は既存の規則を使う。
- [x] 未一致CASEの評価時エラーと、singletonの文字列domainに限定したvariant-tag。
- [x] select-seq / sort-seqのcallback IRとassert。選択は順序・重複を保ち、sortはTLCと同じ挿入順で新要素と直前要素を比較する。callbackのslotを検査し、反復・比較でworkを消費する。assertはmessageも評価する。
- [x] maxDepth/maxStates/maxWorkとtemporal積グラフの予算を扱う。
- [x] safety IR v1を維持し、明示v2のexpression定義表とcall / parameter / captureを検証・評価する。未指定の循環とID、arity、capture、frame内slot、phase違反を拒否する。明示recursiveの強連結成分はphase summaryの固定点で検証する。
- [x] v2の引数はcallerのlexical frameを保持し、要求時のcurrent / next / primeで評価する。元の引数の値は、prime・ENABLED・temporal atom・membershipの外でnextを読まず、平らで節の数が256以下のときだけframeの寿命の間再利用する。要求した用途の枠に使える記録がない（`Unevaluated`または`NotMemoizable`）ときは、もう一方の用途の記録も使う。値として記録した引数は関数としての要求に、スカラー（`FlatFunction::Scalar`）として記録した関数は値としての要求に使える。関数として記録した値が合成（`FlatFunction::Composite`）のときは、値として要求すると引数の式を評価し直す。call entryと引数評価（再利用した要求を含む）に各1 workを課金し、枯渇をbounded/workにする。
- [x] v2の関数位置（`T[x]`・`DOMAIN T`）の引数・captureなしの参照も、同じ閉じた定義なら呼び出し側のframeを問わず、遅延関数のkey集合・本体・評価の深さの差（関数の頭）を検査中のArenaに記録して再利用する。keyごとの値は記録せず、選んだkeyだけを毎回評価する。引数のframeを持つ遅延関数（`T == G(5)`）、record・tupleの中の関数、エラー、次状態を読んだ評価は記録しない。再帰する定義の中（呼び出し側がrecursive）で評価した遅延関数の頭も記録しない。値・遅延関数のどちらの頭も、記録が要求の評価深さ・入れ子の深さ・再帰経路を覆わなければ再評価する。定義内の束縛（`Bound`・`Old`）は記録を妨げない。hitは呼び出しの1 workだけを課金して頭の評価を省き、domainの確認とkeyごとの課金は毎回行う。参照しないkeyのエラーは今までどおり出ない。
- [x] v2の引数のない呼び出しがcaptureを持つ場合（LETの値）は、captureが着く元の引数と局所の束縛・EXCEPTの`@`の値を鍵にして、(定義, 用途)ごとに1行を、元の引数を持つframeのうち呼び出し側に最も近いものへ記録する。値と関数位置の用途だけを対象にし、再帰する定義、captureのない呼び出し、prime・ENABLED・temporal atomの中、nextを読む評価、平らでない値、節の数が256を超える値、評価エラーは記録しない。hit時もcall entryの1 workを課金する。
- [x] v2の引数・captureなしの呼び出しでは、呼び出し側のframe（評価の根、引数・captureを持つframeを含む）によらず、非再帰で状態と外の字句環境に依存しない定義の小さい成功値を検査中のArenaで再利用する。区間・内包・量化・`CHOOSE`・EXCEPTの`@`のように、定義の中で閉じた束縛を持つ定義も含む。値の節の数が256を超える定義は参照のたびに評価する。記録した位置より深い要求と、再帰の経路から非再帰の経路の記録への要求は評価し直すので、深さの拒否は記録で変わらない。prime、ENABLED、temporal atomでは使わず、hit時も呼び出しを課金する。
- [x] recursiveフラグ付きv2の自己・相互再帰expression定義。
- [x] v2の共有action定義とStep call。expression/action/temporalのkind、arity、capture、phaseと再帰SCCを検証し、代入・分岐の巻き戻しとcallerの継続を実行する。再帰評価の128段超過はbounded/evaluation、work枯渇はbounded/workにする。
- [x] callのactual/captureは一つのimmutableな親frameを共有する。再利用は上の条件の値に限り、要求時のworkとcurrent/next/primeを維持する。ソース生成の受理範囲とは区別する。
- [x] v2のcallのactual/captureと遅延関数のbodyは、検査の間借りているIRを参照し、呼び出しごとに複製しない。frameは呼び出し側のlocals・EXCEPTのold・親frameを1つずつ持ち、actualとcaptureを1つの列に置く。frameの確保は、locals が空でなければ3回、空なら2回で、actualの数と大きさに依らない（`tests/call_argument_allocations.rs`）。
- [x] nativeのcheck_parallelは1〜256 worker上限を受け取り、適したsafety frontierを並列展開する。
- [x] nativeの複数workerは、重複を除いた新しい状態の軽くないinvariantも並列に評価する。違反・評価エラー・予算切れがあれば番号の順にrootで評価し直し、最初の違反と計数を保つ（[検査](tests/parallel_safety.rs)）。CONSTRAINT・ACTION_CONSTRAINT・SYMMETRYを持つモデルではrootで評価する。
- [x] 遷移が読んだ現在状態の値が同じ親では、その遷移の評価を省き、記録したworkと生成数を加える。1 workerでも複数workerでも働く（[実装](src/safety_reuse.rs)）。対象は変数が2〜64個で、temporal property・fairness・CONSTRAINT・ACTION_CONSTRAINT・action property・SYMMETRY・半順序・被覆・graphの出力・外部cacheのない検査。表はworkerごとに持ち、worker間では共有しない。容量を超えた後は新しい記録を足さない。
- [x] 複数workerの展開は、引数なし定義の記録をrootから引き継ぐ。workerが新しい記録を作った区間は、rootで順に展開し直して記録をrootに残す。展開し直す回数は定義の数の2倍までで、超えた後はworkerの結果を使う（[検査](src/safety_parallel.rs)）。
- [x] 軽いscalar・狭いfrontier・action/temporal property・fairnessは逐次へfallbackする。Wasmは逐次check。
- [x] `check_adaptive`と`SafetyOptions::adaptive_workers`は、並列にする得のない区間も逐次で展開する。直前の区間の費用（work＋5×確保した要素の列の数）から次の区間の費用を見積もり、合計24,000以上・生成1つあたり12以上の区間が、見送った分を含めて48,000に届いた後だけworkerへ送る。最初の層は16状態を展開してから決める。時計を使わないので、同じ要求の応答は変わらない。`check_parallel`は幅16以上の層を必ずworkerで展開する。SYMMETRYを持つモデルは対象外（[検査](src/safety_schedule.rs)、[計画と計測](../../evals/plans/0182-adaptive-workers.md)）。
- [x] Rust rlibとしてnative/Wasmへビルドでき、idealis-coreやparser、外部solverには依存しない。
- [x] 関数・record・sequenceのimmutable domainを共有し、64要素以下の全Boolまたは全Int(0/1)を別tagのbit列に保持する。混在・範囲外・65要素以上はScalar列へ戻す。公開Value/IRとcanonical identity、workを維持する。
- [x] domainと関数のhash衝突を完全比較し、worker新規domainのkey/payload Refをrootへremapする。root所属domainはimmutableに共有し、所属metadataを等値性へ含めない。
- [x] Int/Ref domainのlookupは候補添字のkey一致を検証し、一致しない場合は線形検索へ戻す。疎なdomainと意味順がRef割り当て順と異なるdomain、欠落key、更新後の元の不変性を保つ。
- [x] packed関数の型と完全に一致する有限rangeのmembershipでは、domain確認後に同じ要素数の論理workを一括計上する。workerのbudget付きoverlayは既存の要素順へ戻す。通常の関数検査も値だけのowned iteratorを使う。
- [x] native forkはroot domainが16個以下なら、64 key以下のdomainにworker専用wrapperを持ち、参照カウンタを分離する。merge後はcanonical rootへ戻し、対象外は通常のArc共有へ戻す。

- [x] 汎用Scalar列の関数更新は、コピー前のborrowed viewでbase/localの既存値を検索する。hash衝突はdomain/payloadを完全比較し、新規の値だけを確保する。packed値とpackedへの復帰、workと深さの検査を維持する。

- [x] packed関数の内部hashはdomain/payload/型saltをfmix64で混合する。公式C++の7出力、固定4,096値の分布、Bool/Intの衝突で完全比較とcanonical identityを検査する。汎用関数のhashと公開Value/IRは維持する。

- [x] 値の全順序（`total`）と比較可能性（`comparable`）は、左右が同じScalar（同じ参照）なら子を辿らずにEqual・Okを返す。値はhash-consingされ、同じ参照は同じ内容なので、返す値・誤り・workは変わらない。共有された幅の広い子を持つ値の比較は、共有の子の幅に依らない呼び出し回数になる（`src/safety_comparison_tests.rs`）。

- [x] immutableなprogramのData式をslotへ登録し、Arenaごとに初回成功後のScalarをcacheする。未評価分岐の値を先に評価せず、失敗・状態依存式をcacheしない。未登録の式は従来の評価へ戻り、workerのlocal Refはmergeでremapする。
- [x] Data式のslot索引では内部address専用hashと完全なkey比較を使う。ユーザー値・集合・関数・探索状態のhashと等価性、lazy評価・work課金は変更しない。
- [x] 連続するbindの後続が読まない束縛を持つ場合、読む束縛の値の組ごとに後続を一度だけ評価し、同じ組では記録したsuccessor列を同じ順序でvisitorへ渡し直す。状態・生成数・反例・探索順を維持する。再生では継続の入口とsuccessorごとに1 workを課金し、workは変更前を超えない。計画はPreparedProgramがprogramの持つbranchにだけ作り、複製したbranchとENABLEDを含む後続は従来の評価へ戻す。記録は1回の展開の中だけで使い、継続とsuccessorの件数に上限を持ち、再生のない並びでは記録をやめる。

- [x] 任意のcheck_incrementalで、同じbuild・Next・全definition・変数順とportable状態について、完了したsuccessor列だけを再利用する。Init・property・constraints・deadlock・temporal/fairnessは毎回検査し、visitedや過去の合否を引き継がない。保持状態数の上限、snapshotのSHA-256検査と同じnamespaceのmerge・競合拒否を扱う。この経路は逐次探索で、分散BFSやcheckpoint再開ではない。
- [x] 状態keyとsuccessor列のportable変換は1展開64 KiBの保守的な予算で制限する。共有値のサイズを複製前に計算し、超過時や保存容量不足時は通常のstreaming探索を続け、不完全な展開を保存しない。
- [x] ExpansionOptions.enabledは既定false。無効なら通常のcheckへ委譲し、cacheを参照・更新せず、今回のhit/miss/writeを0とする。再利用には明示trueとbuild digest・保持上限を渡す。

## TLC互換の追加対応

- [x] model valueを文字列と区別して保持・比較し、typed model valueの不正な等価比較を評価エラーにする。portable値のtagはmodel-value。
- [x] 整数のfloor division、正の除数によるmodulo、非負指数のpower。ゼロ除算・0^0・i32 overflowは評価エラー。
- [x] 有限domainの式CHOOSE。正規化した順序の最初の一致を選び、tuple pattern、短絡と無解時エラーを扱う。文字列や record の intern 順が選択に影響しうる場合は、候補が一意と確認できなければ拒否する。Step::Chooseによる状態の候補代入とは別。
- [x] state/action constraintで探索を制限する。除外する境界候補もinvariantと対応するpropertyを検査し、除外をdeadlockとは扱わない。completeは制約後のグラフに対する結果。
- [x] 時間論理のforall/existsを定数の有限domainで展開する。tuple、空domain、入れ子を扱い、展開もwork予算を消費する。
- [x] temporal展開の訪問済み式は256式以下で固定長bit集合に保持し、それより大きいpoolはHashSetへ戻す。todo/next/pendingの順序とworkのtickは変えない。
- [x] temporal atom の真偽値は property ごとに、式と到達状態または元の graph edge の組で再利用する。次状態を読まない評価と、現在状態から候補を列挙する `ENABLED` は状態単位。キャッシュの行データは64 MiBまで。ヒット時も tableau の訪問と定義への入口を課金し、式の再評価にかかる work を省く。
- [x] fairness が recurrence と強公平性の形の連言なら、性質の積 SCC 上で判定する。弱公平性だけの構成も、到達グラフの辺に反復条件のラベルを付けて検査する。元グラフの辺ごとに最大64 bitの条件ラベルと1 bitの評価済み印を使う。lasso のすべてのループ辺が必要な永続条件を満たし、それぞれの反復条件を満たす辺がループにある。未分類の式やラベル用メモリの確保失敗は合成 tableau へ戻る。先行評価が深さの上限に達した場合は、残りの work 予算で合成 tableau を試す。native は `RTLC_FAIRNESS_TABLEAU=1` で常に合成 tableau を使う。work と lasso の形は経路により変わる。
- [x] 単一の2〜64個のuntyped model value群に対する限定SYMMETRY。全群をdomainに持つ関数のInt/Boolまたはflat recordと、node部分集合を扱う。recordのfield名・Int/Bool型を関数内で揃える。同じnodeの関数値・集合所属を同じ行として完全比較する。個別の群要素・順序依存式と未対応shapeは拒否する。
- [x] 同一視用keyと具体状態を分離し、元の具体状態から探索・traceを作る。node行を連続配置し、検査済みの先頭recordと同じScalarだけschema再構築を省く。key構築と代表選択の論理workは同じ値でも維持する。宣言がInit/Next/invariantを保つことは利用者の前提で、gateをequivariance証明とは扱わない。
- [x] SafetyOptionsのsymmetry_actionsはopt-in。先頭に単一node bindingを持つbranchの同じ行を代表だけ展開する。Init・複数binding・tuple binding・全群以外のdomainは通常展開。generated/workは削減後の計数。
- [x] nativeのsymmetryは64状態以上のfrontierを並列展開する。rootへのRef移送後に逐次にkeyを照合し、代表展開とも併用する。狭いfrontierとWasmは逐次へ戻す。
- [x] SafetyOptionsのpartial_orderはopt-inで逐次実行する。invariantと他branchが参照せず、他branchが戻せないBool flagのFALSE→TRUE操作だけを先に実行する。依存・未知の式・不正な状態型では通常展開へ戻す。temporal/fairness・constraint・initial/action propertyでは通常探索、SYMMETRYとの併用は拒否する。元のグラフの最短反例は保証しない。
- [ ] 一般のSYMMETRY、複数群、typed model value、node参照やrecord内のnested payload、temporal/fairness・constraint・initial/action property・coverageとの併用。
- [ ] 任意の独立性解析や循環に対応する一般のPOR。現在の限定PORの条件外への適用。
- [ ] VIEWによる状態の同一視。
- [ ] ディスクへの状態・queueの退避とcheckpoint/resume。
- [ ] seed付きのIR simulation、DFID探索。
- [x] check_with_coverageの逐次action coverage。initial/nextのIR branch順を保ち、attempts、enabled、generated、distinct、受理時の検査を含むworkとunattributedWorkを返す。resultとwork予算は通常checkと一致する。
- [ ] 式・source locationごとのcoverage、TLCの全cost model、並列coverage。
- [ ] TLC CLIの全オプションと反例出力形式。ALIASはcompiler/host側の未対応項目。

## 移植性・追加保証と対象外

- [ ] TLA+の構文解析・名前解決・IRへのコンパイル、TLC CLI全体の互換性。
- [ ] 無限状態の完全探索、任意のTLA+構文やSMT理論。TLC互換性の不足とは別に扱う。
- [ ] Wasm内部の探索マルチスレッド、temporal/fairness探索の内部並列化。
- [ ] 型別命令VM、訪問済み照合やstate受理の内部並列化。0059の試作と0061の命令IDによる直接実行は後退があり不採用。
- [ ] liveness反例の最短性、fairnessを満たすbehaviorの存在の別証明。
- [ ] このcrate単体のブラウザJSON ABI。Wasm境界はidealis-coreが提供する。

## 制約と根拠

- [x] complete / bounded / empty / 各違反 / 評価エラーを区別する。boundedやemptyを安全の証明にしない。
- [x] 型所属はidentity range map-setを列挙せず判定する。所属の和ではTLCと同じく、有限リテラル集合や整数区間を優先し、両側がその形なら先に和を作る。差の左側がその形なら先に差を作る。それ以外の和と差の所属は短絡評価する。通常値のmap-setと、所属以外の和・差は列挙を維持する。
- [x] 所属判定で同じ有限集合の和・差を繰り返し使うとき、モデル値を含まない同一の Arena 内で成功した結果を再利用できる。左右の順序と演算を区別し、再利用時も列挙と比較の work を消費する（[実装](src/safety_values.rs)、[検査](src/safety_expressions.rs)）。
- [x] v2の動的評価の入れ子は、再帰しない経路で256まで、再帰する定義に入った経路で128まで。再帰経路の超過は`bounded / evaluation`、再帰しない経路の超過は`Safety evaluation nesting exceeds 256`のprotocolエラー。引数が`Parameter` / `Capture`だけの転送は1つのloopでたどり、hopごとに`consume(1)`と深さの判定を行って転送の段に積む。256は評価の再帰の段だけと比べ、128・葉の検査・ENABLEDのsubscriptの見積もり・遅延関数のsnapshotは転送を含めた合計と比べる。定義内expression深さ48や既存v1の制限とは別に扱う。
- [x] v2は、`and`の`left`が直接`and`である連鎖（`or`も同じ）と`if`の`alternative`が直接`if`である連鎖を、評価・遅延関数・membershipのIF・構造の検証・metadataの解析で明示的なloopでたどり、連鎖全体を定義内expression深さ48と動的評価（再帰しない経路は256、再帰する定義に入った経路は128）の1段と数える。評価順・短絡・最初のエラー・workは変えない。v1の数え方は変えない。v2は式の木の根からのIRの深さ128を超える入力を`Safety IR expression nesting exceeds 128`で拒否する。
- [x] 評価の再帰で積まれるframeを小さくするため、`eval_operator`と`eval_scalar_operator`の腕を別の関数に分けている。式の演算子・値の演算子・call・membership・量化の束縛・ENABLEDのstep・binderのlocals・遅延関数・時間論理・引数の転送・EXCEPTの入れ子・関数適用・actionのstepに、membershipと関数適用の先への転送・captureの転送・`Parameter`と`Capture`が交互に並ぶ転送を加えた17種類が、動的評価256の直前で受理され直後で型付きに拒否されることを`tests/evaluation_stack.rs`が検査する。要件はreleaseが2 MiB、debugが8 MiBのthreadで、debugの2 MiBのthreadは約240段を超えると中断しうる。並列探索のworkerのthreadは8 MiBのstackを明示し、`safety_parallel.rs`のunit testと`tests/parallel_stack.rs`が検査する。
- [x] workはwall timeや厳密なメモリ上限ではない。並列探索で展開やinvariantのworkが残りの予算を超えた区間は、rootで順に評価し直す。打ち切りの応答は、同じworker数なら繰り返しても変わらない（[比較](../../evals/experiments/parallel-successors/compare.py)）。完走する探索のworkも、集合への所属の結果を最初に求める費用を各workerが払うので、worker数で数単位違うことがある。報告するworkはその実行で使った量で、完走に必要な最小の予算とは限らない。打ち切りのときの状態数・生成数・workは、worker数が違えば同じとは限らない。
- [x] 集合foldの文字列・record、関数key幅等の制限を維持する。ただし要素が1個以下、body が要素を読まない、body が累積値に`\union`で集合を足す（足す集合とIFの条件が累積値を読まない）fold は、文字列・recordを含んでも受理し、固定TLCのログと照合する。要素が1個以下の集合でも、その要素の中の入れ子の集合・関数のdomain・recordが比較可能であることを先に確かめ、比べられない組があれば従来の拒否を返す。累積値は、足す`\union`の直接の被演算子でなければならない（`acc \union ({elem} \union {"x"})`は受理し、`(acc \union {elem}) \union {"x"}`は受理しない）。body が要素を選ぶ形（`IF` / `CASE` の条件が累積値を読まず、選ばれない枝が累積値そのものを返し、選ばれる枝が累積値を読まない。`call` の中は累積値を渡す引数・captureの位置でたどり、fold の body が`call`のときも、累積値と要素を渡す引数・captureの位置は問わない。`call`の入れ子は64段までで、fold の callback 自身の`call`は数えない）の fold は、選ばれた要素が1個以下なら受理し、2個以上なら選ばれた要素が文字列・recordを含まない場合と、同じdomainで1つのkeyの値だけが違い、その違う値が（入れ子の中も含めて）文字列・recordを含まない場合に受理して、固定TLCのログと照合する。単一の整数リテラルを条件付きで足す、Boolの連言・選言を累積する、整数のmin/maxを選ぶ形は受理する。Boolの各寄与を評価し、任意の順序で評価エラーを隠さないことを確かめる。要素が2個以上で文字列・recordを含む集合に比べられない組（fieldの種類の食い違いなど）がある場合は、受理する前に従来の拒否を返す。累積値に足すfoldのbodyが評価エラーの場合と、結果の要素に比較できない組（整数と型付きmodel valueなど）がある場合は、従来の拒否を返す。置き換えない例外は、要素が1個の集合（bodyのエラーをそのまま返す）、`Unsupported TLA input`で始まる別の拒否、予算切れ（`budget`・`evaluation-budget`）。要素を選ぶ形のfoldでは、bodyのエラーも従来の拒否になり、置き換えない例外は`Unsupported TLA input`で始まる別の拒否、予算切れ、入れ子の上限のエラー`Safety evaluation nesting exceeds 256`である。累積値に足すfoldでは、この入れ子の上限のエラーも従来の拒否に置き換わる。要素が2個以上でmodel valueを含む集合foldは未対応。汎用Valueのvariantの存在だけで対応とは数えない。
- [x] 各要素について累積値をそのまま返すか選び直す形の集合foldと、累積値を読まずに要素依存の値で置き換える形の集合foldでは、後ろから選び、上書きされる値と未使用の初期値を評価しない。文字列・recordを含む集合で選び直す形では順序の検証を維持する。

[README](README.md)、[IR](src/ir.rs)、[探索](src/safety.rs)、[関数値](src/safety_functions.rs)、[値の登録・移送](src/safety_values.rs)、[時間的性質](src/temporal.rs)、[定数の準備](src/safety_prepared.rs)、[限定symmetry](src/safety_symmetry.rs)、[適用条件](../../docs/symmetry.md)、[並列探索](src/safety_parallel.rs)、[回帰](tests/parallel_safety.rs)、[有限対応の比較入力](../rtla-compiler/tests/finite-support.json)、[対応fragment](../../docs/rust-safety.md)を参照。

[限定POR](src/safety_partial_order.rs)と[optionの制限](../../docs/reductions.md)を参照。
[README](README.md)、[IR](src/ir.rs)、[v2契約](../../docs/safety-ir-v2.md)、[定義検証](src/safety_definitions.rs)、[探索](src/safety.rs)、[時間的性質](src/temporal.rs)、[並列探索](src/safety_parallel.rs)、[回帰](tests/parallel_safety.rs)、[有限対応の比較入力](../rtla-compiler/tests/finite-support.json)、[対応fragment](../../docs/rust-safety.md)を参照。

v2のmembership descriptorは条件分岐の選択枝へ用途を保ち、未選択枝を評価しない。通常の値評価とv1の列挙は維持する。

- [x] 明示v2の非共有anonymous expression/action/temporal frameを扱い、callerのbinder・old・引数を遅延参照する。入口と引数要求へ各1 workを課金し、v1・既存上限を維持する。sourceのLET内の`@`はcompilerがlowerする。

[追加対応と独立比較](../../evals/iterations/0070-tla-coverage.md)を参照。構文受理・有限実行・証明の検証を区別する。

- [x] v2のtemporal定義とTemporalFormula callを受理する。ID・arity・capture・body kind・Next phaseと到達する子を検証し、temporalの循環はrecursive指定でも拒否する。入口と要求のworkはanonymous frameと同じ。v1と既存envelopeは維持する。
- [x] v2の関数選択とDOMAINはalias・actual・IF・record/tupleを通る遅延関数を扱う。所有するcurrent/next/locals/old/prime/frame snapshotから必要なkeyだけを評価し、完全な値が必要なら有限domainを実体化する。永続的なlazy値tagを追加せず、再利用する値は平らな所有の値に限る。
- [ ] EXCEPT target、fold、membershipなど全観測位置での一般の遅延関数互換。通常のScalar経路は全値を評価する。

[追加範囲とworkの区別](../../docs/frontend-semantics.md)、[temporal call検証](tests/temporal_calls.rs)を参照。
