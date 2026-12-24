# ralloy

[対応範囲・非対応のチェックリスト](SUPPORT.md)を参照。

Alloyの関係モデル（静的な構造と、Alloy 6のvarによる状態の列）を、有限スコープ内で検査する実験用Rustライブラリ。Node、JVM、Z3、idealisの他crateへ依存せず、同じ実装をnativeとホストimport不要のWasmへビルドする。Alloy AnalyzerのSAT変換やAlloy全体を移植したものではない。

## Rustから使う

```sh
cargo add ralloy@0.0.1
```

```rust
use ralloy::{Model, Status};

fn main() -> Result<(), ralloy::Error> {
    let model = Model::parse(
        "sig Node { edge: set Node } fact { no iden & edge } \
         assert Acyclic { no iden & ^edge } \
         check Acyclic for 2 but exactly 2 Node, 0 Int",
    )?;
    let result = model.analyze(0, 2_000_000)?;
    assert_eq!(result.status, Status::Counterexample);
    println!("{:?}", result.instance);
    Ok(())
}
```

`Model::parse`は全宣言とcommandを検査する。`commands()`はkindと解決済みscopeを返し、`analyze(index, max_work)`で1つを実行する。`Analysis`はcommand、status、instanceとwork/candidates/factInstancesを持ち、serdeでJSONへ変換できる。

## 実装のスナップショットを検査する

`Model::check_instance(command, &instance, max_work)`は、渡したsig/fieldを固定して評価する。atom名には実装のIDを使い、全sigと全fieldを明示する。別の充足する構造を探索し直さない。

結果は`InstanceCheck`で、matched、mismatch、invalid、unknownを返す。宣言とfactを満たしcommandの式が真ならmatched、式が偽ならmismatch。check commandもassertの真偽を返すため、反例はmismatchになる。scope・宣言multiplicity・factの違反はinvalidで、reasonはscope/declaration/facts。性質違反はproperty、予算切れはwork。matchedのreasonはnull。未知の宣言・atom、重複atom/tuple、fieldの欠落、builtin Intとのatom名の衝突はprotocol error。

これは1つの観測構造への適合性検査。未観測の入力や時間的な実装の振る舞いを保証しない。workは構造の検査と式の評価を数え、parserとJSON復号の費用を含めない。

## 宣言の依存とlint

`Model::outline()`は、構文木から宣言（sig・field・pred/fun・assert・fact・command）と、それぞれが参照するsig・field・pred/funを返す。量化した名前・引数・signature factの`this`は参照に数えない。`check A`と`run P`は`target`に対象の名前を持つ。commandを解析しないので、work予算を使わない。

`Model::read_outline(source, modules)`（JSONLの`outline` request）は、解析のための検査を通さずにoutlineを返す。型検査もscopeの上限もなく、宣言は種類ごとに1024個まで、commandが無いmoduleも読める。sigが62個を超えるモデルや、`sig S in A + B`（2つ目以降の親は`parent.others`）のように解析できないモデルの依存を描くためのもの。`Model::parse`はこれまでどおり解析の上限で拒否する。

`Model::lint(max_work)`は次を返す。

| rule                     | severity | 内容                                                                                                            |
| ------------------------ | -------- | --------------------------------------------------------------------------------------------------------------- |
| `vacuous-premise`        | suspect  | `前提 implies 結論`の形のcheckで、factとcommandのscopeの下で前提を満たす構造がない。結論を検査せずに成り立つ    |
| `premise-unknown`        | unknown  | 前提をwork予算内で決められなかった。合格として扱わない                                                          |
| `unchecked-assertion`    | warn     | どのcheckにも使われないassert                                                                                   |
| `unreferenced-signature` | warn     | 式・親・fieldの列・使われるfieldの所有者のどれにも出ないsig。使われる親の`one`の子は使われるとみなす            |
| `unreferenced-field`     | warn     | どの式にも出ないfield                                                                                           |
| `expectation-mismatch`   | suspect  | `expect N`を持つcommandの結果が期待と違う。0はinstance（checkでは反例）がないこと、それ以外はあることを期待する |
| `expectation-unknown`    | unknown  | `expect N`を持つcommandをwork予算内で決められなかった。期待どおりとして扱わない                                 |

未使用の宣言の3つのruleは、`open`したmoduleの宣言を対象にしない。outlineの各宣言は、`open`したmoduleのものなら`module`にそのpathを持つ。

前提はcheckと同じscopeのrunとして解析する。最上位の`implies`だけを見て、量化の内側の前提は検査しない。bit幅の桁あふれに結果が依存するかは判定しない（ralloyに桁あふれを禁止する解析がないため）。

## 対応するサブセット

- sigとone/lone/some、`abstract`、`extends`、親が1つの`in`、一括宣言、signature fact。`enum E { A, B }`は、abstractな`E`と、それをextendsする`one sig A, B`にし、Alloyと同じく`util/ordering[E]`をモデルが書けない名前で開く。`first`・`next`などの順序は宣言の順に固定する。名前が一意なfield。fieldの既定multiplicityはone。`A -> B`・`A -> B -> C`と`A m -> n B`で4項までのfieldを書ける。fieldの範囲は式でもよい（同じsigの別のfield、和、括弧、arrowの両側の多重度）。sigだけの鎖でない範囲は、式から列のsigを推論し、`f in 範囲`と多重度をsignature factにする。`in`の右辺の多重度付きarrowも同じ制約に展開する。
- fact、引数付きpred/fun（引数は既定の`one`）、名前付きassert、run/check（`run name { … }`のように名前と本体の両方も書ける）、全体scopeと型ごとの上限・exactly、`expect N`。scopeを書かないsigは、Alloy 6.2.0のScopeComputerと同じく、abstract sigなら子のscopeの和、scopeのあるabstract sigの子で1つだけ決まっていないものなら親の残り、最上位なら全体scope、子なら親のscopeにする。`exactly`・`one sig`・`util/ordering`でatomの数が決まる`extends`の子は親のscopeで切り詰めず、親のscopeを子孫が必要とするatomの数まで上げる（ScopeComputer.computeLowerBound）。`in`のsubset sigは上げた後の親のscopeを上限にし、`one`・`lone`のsubset sigは1にする。`for 2 A`のように全体scopeを書かず、どの規則でも決まらないsigはscope errorにする。呼び出しは`P[a, b]`・`a.P[b]`・`p.f`、それ以外の`r[x]`はbox join。`(s.data)[n]`や`a.(e.pre)[x]`のように名前でない式のbox joinも同じで、`.`のほうが強く結び付くので`a.e[x]`は`x.(a.e)`。sig factの中の自分のfieldの`f[x]`は`(this.f)[x]`。同じ名前のpredとfunは、引数の数が違えば両方を宣言でき、呼び出しの引数の数で選ぶ。`s.name`で`name`が引数1つのpredと引数なしのfunの両方なら、`s`がpredの引数のsigの外にあるsigのときだけfunとのjoinにする（Alloyは型で選ぶ）。
- 関係の和、差、交差、積、join、転置、推移閉包、反射推移閉包、domain/range制限。
- 等価・包含、論理結合、単一atomを束縛するall/no/some/one/loneとdisj。集合の内包`{x: A, y: B | f}`（各変数は単項の範囲）。
- none、univ、iden、Int、String。noneは単項の空集合で、二項の空関係はnone -> noneと書く。既定4-bitのInt atomはuniv/idenへ含める。0 Intも指定できる。
- 整数リテラル、`#e`、`plus`などの算術と比較。Int型の関係は値の和として整数になり、値はbit幅の2の補数で桁あふれする（Alloy 6.2.0の既定）。
- fieldとsigの`var`、`always`・`eventually`・`after`、過去の`once`・`historically`・`before`、二項の`until`・`releases`・`since`・`triggered`、順次の`a ; b`（`a and after b`。最も弱く右結合で、量化子や`let`の`|`の本体はその前で終わり、ブロックでは次の式1つだけとつなぐ）、prime（`e'`）、`N steps`（既定10）・`exactly N steps`・`L..N steps`。stepsは1〜32までで、`L..N`は1 ≤ L ≤ N ≤ 32のときに解き、32を超えるstepsはresource errorにする。Alloyは長さLからNのtraceを探すが、短いlassoはloopを1つ遅く入ればN状態のlassoになるので、どれも長さNのlassoと同じ答えになる。`L.. steps`（完全なモデル検査）と`exactly L..N`、scopeの増分、sigやIntの範囲は未対応として拒否し、Alloyが拒否する`0..N`・終わりが始まりより小さい範囲・1から始まらない`L..`はscope errorにする。traceは長さstepsのlassoで、SATへ展開して解く。loopの状態は訪れるたびに過去が長くなるので、式の過去の演算子（`since`・`triggered`を含む）の入れ子の深さだけloopを展開し、状態を位置と周回の組で数える。varのfieldかvar sigを含むモデルでは、signature factと式の範囲のfieldの宣言を、Alloyの`TranslateAlloyToKodkod`と同じく`always (all this: S | …)`にして各状態のその状態の所属について確かめ、factは最初の状態だけで確かめる。Instanceは静的なfieldを`fields`、varのfieldとvar sigの所属を状態ごとに`trace`、最後の状態の次を`back`に持つ。var sigの`signatures`は、どれかの状態で所属するatomを並べる。
- var sigのatomはscopeで決まり、各状態で所属が変わる。Alloy 6.2.0のBoundsComputerとScopeComputerに合わせて、次のように扱う（#207）。
  - 親の所属の中にあることと多重度（`one`・`lone`・`some`）は状態ごとに成り立つ。var sigのscopeは、trace全体で所属するatomの数の上限になる。var sigの`one`は各状態でちょうど1つ、`lone`は各状態で高々1つ（空でもよい）のatomで、どちらも状態ごとに別のatomでもよい。
  - `extends`の子のどれかがvarなら、atomはtrace全体で子の1つにしか所属しない。abstractな親は各状態で子の和になる。子に一度所属したatomは、親にある間はその子にある。そのため静的な親のvarな子は変化しない（Alloyも冗長と警告する）。
  - var sigの中の静的なsigは、各状態で親の所属の中にある。fieldの宣言は、var sigのfieldでもvar sigを列に持つfieldでも、範囲が式でも、各状態でその状態の所属について成り立つ。runの`some r: V -> T`のskolemは最初の状態の関係になる。
  - `univ`・`iden`はその状態にあるatomだけを含む。var sigのexactなscope、および他のsigの中のvar sigへのscopeは、Alloyと同じくscope errorにする。`util/ordering`のvar sigは未対応として拒否する。

signatureは最大62個（型のマスクの64 bitから`Int`と`String`を除いた数）、fieldは最大32個、predとassertは合わせて128個、signatureのscopeは最大8、Intは0-5 bit、全体は64 atomまで。2列以上のfieldで、ownerのatomごとのtuple空間が64を超えるcommandは、列挙を飛ばしてSATだけで解く。SATで解けない（`div`・`rem`を含む）commandはresource errorにする。instanceの検査は、実際のtuple空間が64を超えるfieldを、64 bitの行ではなくtupleの集合として持ち、宣言と多重度をそのtupleで確かめる（列の積は作らない）。scopeの上限8は、upstreamで8を超えるモデル（hotel2、ringElection2など）の残りのcommandが上限を16にしても1億workで決まらなかったので、変えていない。sourceは1 MiB、10万token、tokenは256 bytes、parserの入れ子（括弧や前置演算子での再帰）は48段、構文木の高さは64段まで。高さは根を1段とし、呼び出し解決（`r[a, b]`のbox join）と`let`の置換の後に、呼ぶpred・funの本体を呼び出し位置に足して測る。両方のbackendは呼び出し位置で本体を展開するからである。parser・型検査・評価器・SATの符号化はどれも木を1段ごとに再帰でたどり、Wasmの既定と同じ1 MiBのstackではSATの符号化が87段で溢れたので、どの段も同じ64段を上限にして`expression height exceeds 64`で拒否する（#307）。`let`の置換は1 sourceで1048576ノードまで。`and`・`or`・`+`・`&`の連なりは、16項を超えると高さが対数になるよう組み直すので、項の数に上限はない。`-`などの結合的でない演算子の連なりは高さの上限に従う。超える入力はresource errorにする。

`open path [as alias]`は、hostが渡したmodule（pathからsourceへの対応。`Model::parse_with_modules`、JSONLの`modules`）か、組み込みの`util/boolean`を読み込む。読み込んだmoduleの宣言は1つの名前空間へ合わせ、`alias/Name`・`path/Name`・`this/Name`は`Name`を指す。同じmoduleを何度`open`しても1回だけ読み、そのmoduleのcommandは使わない。引数のない2つのmoduleが同じ名前を宣言するとエラーにする。

引数付きのmodule（`util/ordering[S]`など）は、引数の組ごとに1つのinstanceとして読み、宣言を`alias/Name`（aliasがなければ`path/Name`）に改名する。修飾のない名前は、`open`を何段たどってでも届くmodule（instanceと、共有の名前空間に開いたmodule）のうち、それを宣言する1つに解決する。複数のmoduleが宣言する名前は、量化子や引数の束縛を読んだあとで解決する。束縛された名前はその変数のまま、それ以外は、同じ項数の関係で定義域が互いに素なsigのときだけ、それらの和にする。和にするのはjoinの左右か、その転置・閉包の中だけで、joinの外の使用は未対応として拒否する（Alloyも曖昧として拒否する）。関係はfieldか、引数がなく2列以上を返すfunで、funは宣言した結果の型の1列目のsigへdomain制限する。Alloyはjoinの相手の型で1つを選ぶが、ほかの関係は別のsigのatomから始まるので、joinした値は同じになる。1列のfun（`first`など）は、置かれた場所の型で1つを選ぶ。型は、比較・`in`・差・積の相手と、pred/funの引数が宣言したsigで、相手の型（最後の列のsig）は、sig、その型で束縛した名前、field、fieldで終わるjoin、1列のfunの結果と、それらの差・積・和から読む。joinの右に置かれた2列以上の関係は、左の型が定義域と重なる1つがあればそれを選ぶ。引数1つのpred/fun（`k.nexts`・`min[ks]`）は、引数の型と1つ目の引数のsigが重なる1つを選ぶ。型が読めないか、候補を1つに絞れなければ拒否する。sig・引数が2つ以上のpred/fun・項数の違う関係・定義域が互いに素と言えない関係の重複は、未対応として拒否する。enumの順序の関係は、モデル自身の同じ名前・項数の関係とも、ローカルの名前の外で同じ条件で和にする。`this/next`のように修飾した名前は、その宣言だけを指す。1つのmoduleの複数のsigが同じ名前のfieldを持つとき（hotel1の`Room.keys`と`Guest.keys`）、fieldを`Owner.name`に改名し、`x.keys`・`S <: keys`・`x.^keys`・`x.*keys`は`x`・`S`の型が重なるsigのfieldを、`x.~keys`と`keys.y`（`y`は集合）は最後の列の型が重なるfieldを選ぶ。sig factとfieldの範囲の中では、そのsig自身のfieldを指す。型で選べない使用（`some keys`など）は拒否する。`exactly`の引数はその引数のscopeを固定し、モデル自身の`module m[A]`の引数は新しい最上位sigになる。

関係を量化する式は、Alloyがskolem化する所（runの`some`、checkのassertの`all`、runするpredの関係の引数）で、そのcommandだけの関係`$label_r`として解く。それ以外の高階量化、setを束縛する量化、5項以上の関係は未対応として拒否する。Alloyの型検査全体や全構文の互換性は示さない。

## 結果と探索

| status            | 意味                                                                           |
| ----------------- | ------------------------------------------------------------------------------ |
| instance          | runの式とfactを満たす構造が見つかった                                          |
| counterexample    | factを満たしassertを破る構造が見つかった                                       |
| no-counterexample | factを満たす構造があり、指定scope内（時相モデルではsteps以内）に反例がなかった |
| no-instance       | runの条件、またはcheckのfactを満たす構造が指定scope内になかった                |
| unknown           | work予算で探索を打ち切った。instanceは返さない                                 |

no-counterexampleはスコープ外の証明ではない。no-instanceもスコープ外の不整合を意味しない。未対応、構文・型・scope・protocol違反は`Error`として返し、検査成功へ変換しない。

関係をbit matrixとして評価し、signatureの個数とfieldを列挙する。atom名で区別できないモデルでは、signatureごとに標準のatom名を使う。入れ替えられるatomの重複した枝は、lex-leaderで探索の途中で刈る。`div`・`rem`を含まないモデルのcommandは、まず列挙をwork予算`min(5000, 全体)`で解き、終わらなければ残りの予算で、関係・sigの階層・整数（bitベクトル）をAIGとTseitin変換でCNFにし、ralloyの中のCDCLで解く（0088、0143）。CNFでは、否定されずに1か所からだけ使われるandを使う側へまとめて多入力のandにし、根から見て必要な向きの節だけを作る（Plaisted-Greenbaum）。CDCLは学習節から、他のリテラルの理由から導けるリテラルを除く。SATは、個数の決まった静的なsig（enumの値など）を親のatomの先頭から置き、所属を定数にする（0184-sat-selection）。SATは、まず予算`min(100000, 残り)`で解き、終わらなければ、同じ最上位sigのatomの入れ替えをlex-leaderの制約で断って解き直す（0144a）。この2段目では、解く前に、回路の入力でない変数を有界変数消去（SatELite）で消す。節の数を増やさず、長さ20を超える節を作らない変数だけを消し、解は入力の値から読む。消した変数には段0の値を与え、1段目の決定と後戻りは消去を入れる前と同じにする（0184、0184b）。静的な`one sig`のsignature factがちょうど`pred/totalOrder[elem, first, next]`（`util/ordering`の`Ord`の形）で、elemが静的で最上位・exact scope・中にsigのないsigなら、どの段でも、KodkodのSymmetryBreaker.breakTotalOrderと同じく`first`を最小のatom、`next`をatomの番号順の鎖の定数にし、そのsigをlex-leaderから外す。同じsigの2つ目の順序は固定しない（0183）。workは全段の合計。workは列挙と式の評価を数え、parserの費用やwall clockの上限ではない。

## nativeとWasm

`ralloy` binaryはJSONLをstdin/stdoutで扱う。requestの`kind`は`analyze`・`check-instance`・`outline`（`source`のみ）・`lint`（`source`と`maxWork`）。どのrequestも、`open`で読むmoduleを`modules`（pathからsourceへのobject、省略可）で渡せる。

```json
{
  "version": 1,
  "request": {
    "kind": "analyze",
    "source": "sig A {} run { some A } for 1 but 0 Int",
    "command": 0,
    "maxWork": 100000
  }
}
```

固定instanceのJSONL requestはkindを`check-instance`とし、同じsource/command/maxWorkに`instance: {signatures, fields}`を加える。応答は`kind: instance-check`とInstanceCheck。

成功は`kind: analysis`とAnalysis、拒否は`kind: error`とError。Wasm ABI v1は`ralloy_abi_version`、`ralloy_input_resize`、`ralloy_dispatch`、`ralloy_output_ptr`、`ralloy_output_len`で、同じJSONを扱う。

## Alloyとの差分テスト

`tests/alloy/<group>/*.als`のモデルを公式Alloy 6.2.0（SAT4J）で1回実行し、commandごとに解があるか（runならinstance、checkならcounterexample）を[roracle](../roracle)の`CheckReport`として`tests/alloy/<group>.json`へ保存する。`tests/alloy_oracle.rs`は現在のモデルを登録して保存した答えを`replay`し、ralloyだけを実行する。予算切れ、解析エラー、自分の`check_instance`で再現できないinstanceは一致にしない。モデルを編集して記録し直していなければ、入力の不一致で失敗する。

### Alloyの同梱モデル

`tests/alloy/upstream/`は、Alloy 6.2.0（タグ`v6.2.0`）に同梱された`book/`・`examples/`の83モデルと`util/`を変えずに複製したもの（出典とライセンスは[NOTICE](tests/alloy/upstream/NOTICE.md)）。`just ralloy-upstream-record`は各ファイルをその場でAlloyに渡し、commandを1つずつ（`--command <番号>`）実行して、番号（`00`、`01`…）をキーに`tests/alloy/upstream.json`へ保存する。Alloyのreceiptは同じ名前のcommandを1つにまとめるので、名前ではなく番号で照合する。

`upstream_agrees_with_alloy`は、ralloyが答えたモデルではcommandごとにAlloyと一致することを求める。ralloyが拒否した（エラー）モデルと予算（commandごとに500万work）で決まらないモデルは未対応として理由別に数え、一致には数えない。Alloy自身が解けなかったモデルは除く。一致するモデルの一覧を`upstream.ratchet.json`に持ち、一覧から外れても、一覧にないモデルが一致しても失敗する（一覧を更新して、増えたことを記録する）。

記録にはJavaとAlloyのjarが必要で、再生には不要。instanceがAlloyでも成り立つかは検査していない。

```sh
just ralloy-oracle-record core   # Java/Alloyで記録し直す
just ralloy-oracle-bench         # 各モデルの全commandの解析時間
```

```sh
just ralloy-build
just ralloy-test
just ralloy-example
```

[Alloy言語仕様](https://alloytools.org/spec.html)とAlloy 6.2.0のparser/ScopeComputerを参照した。出典はNOTICEへ記録する。
