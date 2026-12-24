# ralloyの対応チェックリスト

チェック済みは静的なAlloyサブセットを有限scopeで検査する範囲。未チェックは未対応または対象外で、実装予定を約束しない。

## 対応済み

- [x] sig: トップレベル・`abstract`・`extends`・親が1つの`in`、one/lone/some、`sig A, B {}`、signature fact。子の明示scopeは親を超えず、one/exactlyの子は親を広げる（0080）。
- [x] scopeを書かないsigは、Alloy 6.2.0のScopeComputerと同じ順で決める。子のscopeがすべて決まったabstract sigはその和、scopeのあるabstract sigの子で1つだけ決まっていないものは親の残り（0未満は0）、最上位は全体scope、子は親のscope。どの規則でも決まらないsigは、Alloyと同じくscopeの不足として拒否する。`exactly`・`one sig`・`util/ordering`で数が決まる`extends`の子は親のscopeで切り詰めず、親のscopeを上げ、`in`のsubset sigは上げた後の親のscopeを上限にする（ScopeComputer.computeLowerBound、#414のreview）。enumのscopeを明示してもAlloyのようには拒否しない（#211）。[テスト](tests/derived_scopes.rs)
- [x] field: 名前が一意で4項まで、`A m -> n B`。fact、assert、run/check、全体scope・型ごとの上限・exactly、`for`なしの既定3（0079、0080）。
- [x] 宣言数はシグネチャ62、フィールド32、述語とアサーションの合計128、コマンド64まで。シグネチャは64 bitの型のマスクを1 bitずつ使い、`Int`と`String`が残りの2 bitを使う（0184-sat-selection）。Alloy同梱のモデルはフィールド11・述語75までを使う。複数名を展開した後の件数を数え、上限を超えた種類・件数・上限を返す。[上限チェック](src/lib.rs)、[境界のテスト](tests/semantics.rs)
- [x] 名前は2文字目から`"`を含められる（`b"`）。`a.r[x]`はdot joinが先に結合して`(a.r)[x]`になる（Alloyの優先順位）。
- [x] 式: 4項までの和・差・交差・積・join・domain/range制限、転置・閉包、比較・論理結合、atomを束縛する量化とdisj、none/univ/iden/Int/String、引数付きpred/funとbox join（0079、0081）。名前でない式のbox join（`(s.data)[n]`）とsig factの中の`f[x]`も読む。[テスト](tests/box_join.rs)
- [x] 整数: リテラル、`#e`、`plus`などの算術、比較。Int型の関係は値の和になり、bit幅の2の補数で桁あふれする（0082）。
- [x] `条件 implies 値 else 値` は、同じ種類の式または同じ項数の関係から値を選ぶ。有限列挙と SAT が同じ結果を返し、反例を評価器で再検査する。[条件式のテスト](tests/semantics.rs)。
- [x] 入れ替えられるatomの対称性を、lex-leaderで探索の途中で除く。2列以上のfieldとsubset sigも扱う（0083、0084）。
- [x] SATでも、小さな予算で決まらないcommandには、lex-leaderの制約で対称性を断つ（0144a）。その段では、解く前に、回路の入力でない変数を有界変数消去で消す（0184、0184b）。
- [x] SATは、個数の決まった静的なsig（exactなscope、またはすべての`extends`の子の個数が決まった`abstract sig`）を、親のatomの先頭から宣言の順に置き、所属を定数にする。enumの値は定数になる。lex-leaderは、同じsigに残ったatomどうしだけを入れ替える（0184-sat-selection）。[テスト](src/sat/mod.rs)
- [x] `div`・`rem`を含まないモデルのcommandは、列挙を5000 workまで試し、決まらなければ残りの予算で関係・階層・整数をSATへ符号化してralloy内のCDCLで解く（0085、0086、0088、0143）。1か所からだけ使われるandを多入力のandにまとめ、必要な向きの節だけを作り、学習節を最小化する。
- [x] 時相（Alloy 6）: fieldの`var`、`always`・`eventually`・`after`、prime、`N steps`（既定10）。長さstepsのlassoをSATへ展開して解き、traceを評価器で検査し直す。時相の演算子のないfactとcommandは最初の状態で、fieldの宣言は全状態で成り立つ（0090）。
- [x] 時相の順次`a ; b`（`a and after b`）と`exactly N steps`・`L..N steps`。`;`の優先順位・結合・量化子の本体との境界はAlloy.cupの`TRCSEQ`の規則に合わせ、Alloy 6.2.0の答えと照合する。stepsの範囲は長さNのlassoで解く（短いlassoは展開すれば長さNになる）。traceは1〜32 stepsまでで、`L..N`は1 ≤ L ≤ N ≤ 32のときに解き、Nが32を超えるとresource errorにする。`L.. steps`、`exactly L..N`、scopeの増分は拒否する（#204）。[テスト](tests/sequence.rs)
- [x] var sig（所属が状態ごとに変わる。abstractなvar sig、varの子と静的な子、fieldの所有者や列のvar sig、trace全体のscope。#207）、過去の`once`・`historically`・`before`（loopを過去の深さだけ展開する）、集合の内包、`enum`、引数の数が違う同名のpred/fun、`run name { … }`。二項の時相演算子`until`・`releases`・`since`・`triggered`。upstreamの`leader`・`leader_events`がAlloyと一致する。
- [x] enumの順序: Alloyと同じく、enumごとに`util/ordering`を開く（モデルが書けない名前で）。`first`・`last`・`next`・`prev`・`nexts`・`prevs`・`lt`・`gt`・`lte`・`gte`・`larger`・`smaller`・`max`・`min`で、宣言の順に並ぶ。複数のenumや別のorderingが同じ名前を宣言するとき、`next`・`prev`は、宣言した定義域へ制限した関係の和にする（定義域が互いに素なsigなら、joinした値は型で選ぶAlloyと同じ）。和にするのはjoinの左右か、その転置・閉包（`x.*(~next)`）の中だけで、`no next`・`#next`・`^next`のようにjoinの外で使えば、Alloyと同じく曖昧として拒否する（#398）。`first`・`last`は比較・`in`・差・積の相手やpred/funの引数の型で、`nexts`・`min`のような引数1つのpred/funは引数の型で、Alloyのように1つを選ぶ（ringElection1）。型が読めないか1つに絞れない使用と、引数が2つ以上のpred/funは未対応として拒否する。モデル自身や共有の名前空間に開いたmoduleの同じ項数の関係（`next`という名前のfieldなど）とは、ローカルの名前の外で和にし、`this/next`のような修飾はその宣言だけを指す。enumのmemberが`first`などの名前でもmemberのまま順序に並ぶ。`run first { ... }`や`first: run { ... }`のcommandの名前も順序の名前に改名しない（#397）。これらの宣言はAlloyの宣言数の上限に数えず、outlineにはモデルから届くものだけを出す。Alloyはutil/integerの`next`・`max`なども候補にして、型で決まらなければ曖昧として拒否するが、ralloyにutil/integerはない（#208）。[テスト](tests/enum_order.rs)
- [x] 宣言の依存（`outline`）と lint: 未使用の assert・sig・field、前提を満たす構造がない check（`vacuous-premise`）、予算内に決まらない前提（`premise-unknown`）。前提は最上位の`implies`だけを見る。outlineは解析の上限（sig 62個・scope 8）を超えるモデル、commandの無いmodule、複数の親を持つsubset sigも読む。[テスト](tests/outline.rs)
- [x] `open path [as alias]`: hostが渡すmoduleと組み込みの`util/boolean`。宣言を1つの名前空間へ合わせ、`alias/Name`・`path/Name`・`this/Name`を解決する。同じmoduleは1回だけ読み、そのcommandは使わない。名前の衝突はエラー。[テスト](tests/open.rs)
- [x] 引数付きmodule（`open util/ordering[S]`、`module m[exactly A, B]`）: 引数ごとに1つのinstanceとして読み、宣言を`alias/Name`（aliasがなければpath）に改名する。修飾のない名前は、openを何段たどってでも届くinstanceのうち宣言する1つに解決する。複数が宣言する同じ項数のfieldは和にする（joinの相手の型で選ぶAlloyと同じ値になる）。それ以外の重複は拒否する。1つのmoduleで複数のsigが持つ同じ名前のfieldは、joinと`<:`の左の型（閉包も）、転置とfieldが左にあるjoinでは最後の列の型で選ぶ（hotel1、com、chord）。[テスト](tests/overloaded_fields.rs)`exactly`の引数はscopeを固定し、モデル自身の引数は新しい最上位sigになる。組み込みの`pred/totalOrder`も展開する。[テスト](tests/open.rs)
- [x] fieldの範囲は式でよい: 同じsigの別のfield（`addr: names -> some Target`）、和（`Name + Addr`）、括弧（`(Room -> lone Key) -> Time`）、arrowの両側の多重度。sigだけの鎖は今までどおり境界と多重度で直接符号化し、それ以外は式から列のsigを推論して（関係のないsigの和は`univ`）、`f in 範囲`と多重度をsignature factにする。`in`の右辺の`A m -> n B`も同じ制約に展開する。ほかの場所の多重度付きarrowは拒否する。[テスト](tests/ranges.rs)
- [x] 関係を量化する式は、Alloyがskolem化する所で解く: runの`some r: A -> B`、checkのassertの`all`、runするpredの関係の引数。量化した関係は、そのcommandだけが見るfield `$label_r`になり、instanceにも出る。量化の内側のものなど、skolem化できないものは拒否する。[テスト](tests/skolem.rs)
- [x] `private`、`let a = e, b = f | body`、`set`・`lone`・`some`の引数（呼び出しのみ。`run`で量化するものは拒否）、`++`、量化のbodyのブロック。[テスト](tests/parameters.rs)
- [x] `expect N`を構文解析して`Command::expect`に持ち、lintで結果と比べる（`expectation-mismatch`、予算切れは`expectation-unknown`）。[テスト](tests/expect.rs)
- [x] 有限構造の全列挙、`check_instance`、matched/mismatch/invalid/unknownとstatusの区別、native JSONLとホストimport不要のWasm ABI v1。

## Alloyとの差分テスト

- [x] 公式Alloy 6.2.0の答えをroracleの`CheckReport`として保存し、`cargo test`で再生する。5 group・38モデル・178 commandすべてで一致する（0078〜0086）。時相の5モデル・25 commandも一致する（0090）。varを含むモデルのsignature factを各状態で確かめる1モデル・3 commandを足し、6モデル・28 commandが一致する（#414のreview）。導出するscopeの`scopes` groupの6モデル・19 commandも一致する（#211）。exactな子が親のscopeを上げる5モデル・14 commandと、上げた親のsubset sigの1モデル・5 commandを足し、12モデル・38 commandが一致する（#414のreview）。enumの順序の`enums` groupの6モデル・27 commandも一致する（#208）。順次とstepsの範囲の`sequence` groupの3モデル・33 commandも一致する（#204）。var sigの階層・field・scopeの`varsigs` groupの15モデル・76 commandも一致する（#207）。`util/ordering`と`pred/totalOrder`の、SATが鎖に固定する順序と固定しない順序の`orderings` groupの7モデル・32 commandも一致する（0183）。

- [x] Alloy 6.2.0に同梱された83モデル（`tests/alloy/upstream`）を番号ごとに再生し、ralloyが答えるモデルはすべて一致する。一致するモデルの一覧を`upstream.ratchet.json`で固定する。Alloyと食い違うモデルは0件。ralloyが答えないモデル（未対応の構文、宣言数の上限、予算切れ）の理由ごとの件数はテストの出力にある。

[評価0078](../../evals/iterations/0078-ralloy-alloy-oracle.md)から[0086](../../evals/iterations/0086-ralloy-sat-hierarchy-integers.md)を参照。

## 非対応・対象外

- [ ] 親が複数の`in`、`@field`、`run`で量化する`set`などの引数、skolem化できない高階量化、型で選ぶ名前の解決（fieldの和で済むもの以外）、5項以上の関係、`sum`、整数を関係として使う式、0による割り算。
- [ ] 時相: `1.. steps`などの無限の検査、TSのcontractでのtraceの受け渡し、`util/ordering`のvar sig。型で選ぶ同名の解決の一般形。
- [ ] `pred/totalOrder`のAlloyとの食い違い（0183で見つけ、変えていない）: 空の順序（`util/ordering[P]`で`0 P`など）をAlloyは解なしにするがralloyは許す。exactでないsigに自分で書いた順序を、Alloy（Kodkodの`breakTotalOrder`）はsigをscopeいっぱいにするが、ralloyは式の意味どおりに解く。
- [ ] Alloy全体の構文・型検査、`div`・`rem`のSAT符号化。
- [ ] lint: 量化の内側の前提、bit幅の桁あふれに依存する結果の検出（桁あふれを禁止する解析がない）。
- [ ] 固定instanceの一致だけから未観測の実装履歴を保証すること。

## 制約と根拠

- [x] sig 62・field 32・pred/assert 128、sig scope各8、Int 0〜5 bit、全体64 atom、work予算を検査する。fieldのtuple空間が64を超えるcommandは列挙せずSATで解き（hotel3）、SATで解けなければ拒否する。instanceの検査は、そのようなfieldをtupleの集合として読む。[テスト](tests/ranges.rs)
- [x] 同じ`and`・`or`・`+`・`&`の連なりは、16項までは今までどおり左結合の木にし、それより長いものは左から右の順を保って半分ずつに分けた木にする。値は結合の仕方に依らないので答えは変わらず、各passの再帰は項の数の対数で済む。短い連なりも組み直すとSATの回路の形が変わり、コーパスの1モデルでCPU時間が1.5倍になったので、短いものは変えない。2000項の連なりを列挙とSATの両方が1 MiBのstackで答える。以前の「1つの式は512 tokenまで」は、11の振る舞いと12の変数を持つモデルの遷移を拒否していた（#303）。それ以外の演算子の連なり（`a - b - c …`）は高さの上限64に従う。[テスト](tests/wide_expressions.rs)
- [x] 高さの上限は、構文解析の後に木を高くする変換にも掛ける。`name[a, b, …]`は引数1つごとにbox joinが1段増えるので、引数をその段に数える。`let`の束縛は前の束縛を置換で含むので、置換ごとに高さを測り、同じ束縛を2回使って木が倍々に増える置換は1 sourceで1048576ノードを超えると`let substitution exceeds 1048576 nodes`で拒否する。呼び出し解決の後、fact・pred・fun・assert・commandの木の高さを、呼ぶpred・funの本体を呼び出し位置に足して64までに抑える。型検査も検査済みのpredの深さを呼び出し位置に足すので、名前順に検査されたpredの連なりも高さ64を超えれば拒否する（以前は1 MiBのstackで列挙とSATが溢れた）。
- [x] 高さの上限は構文解析・型検査・評価器・SATの符号化で同じ64段（根を1段とし、呼ぶ本体を呼び出し位置に足す）。parserが受け付けた木は型検査と両方のbackendが1 MiBのstackで答え、超える木はどの段でも`expression height exceeds 64`で拒否する。以前はparserが128、型検査が64で、64〜128の木は型検査の`type checking limit`で拒否していた。SATの符号化が1 MiBのstackで87段で溢れるので、再帰をなくさない限り上限は外さない（#307）。[テスト](tests/wide_expressions.rs)[テスト](tests/wide_expressions.rs)
- [x] no-counterexampleはscope外の証明ではない。no-instance、unknown、エラーを合格に読み替えない。

[README](README.md)、[parser](src/parser.rs)、[公開境界](src/lib.rs)、[固定instance](src/check.rs)を参照。
