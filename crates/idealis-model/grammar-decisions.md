# Idealis の文法の意思決定ログ

構文を変更するときは、実装前に、書きたいモデルの例、現行構文で困る点、比較した案と判断基準をこのログに追記する。実装後に、確認した結果と残った疑問を同じ項目に追記する。判断を見直したときは、新しい項目から以前の判断を参照する。

[設計と評価](design.md)に、変更ごとのゴールと意味の証拠を採用判断につなげる規則を記載する。

## レコードをキーにした関係（#385）

書きたいモデル: 座標から駒への関数（TLA+ の `[X \X Y -> Piece]`）と、種類と星の二つで引く表。

困っていた点: 関係は二項で、始点は個体に限られた。盤面は全マスを `enum` で名付けて座標を `fact` に書くか、`set` のレコードにして「1マスに1つ」をガードで守るしかなかった。前者は大きさを `config` で変えられず、後者は制約の書き忘れが見つからない。

判断: 関係の始点にレコードを許す。関係は二項のまま。Issue の第一候補で、実装時に選んだ（ユーザーの指示は「#385 の実装を進めて」で、案の指定はない）。

| 案                                           | 扱い   | 理由                                                                                                                                                   |
| -------------------------------------------- | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| レコードをキーにする                         | 採った | 結合・`r[k] = e`・`map`・多重度の意味が変わらない。参照評価器・explicit・rprob は、レコードの値をすでに持っている                                      |
| 三項の関係 `A -> B -> one C`                 | 見送り | 結合・`keys`・更新・多重度の意味を三項に広げる必要がある。書いたときは `data` のキーを案内するエラーにした                                             |
| 直積の個体 `entity Cell = Col * Row`         | 見送り | 射影と構築の構文が新しく要る。レコードなら `c.x` と `Cell { … }` がある                                                                                |
| 範囲の `entity` をレコードのフィールドにする | 採った | #271 で型エラーと決めたが、ユーザーの判断（2026-12-22、「範囲の型もフィールドに書けるようにして」）で変えた。座標が有限になり、盤面にも `one` を書ける |

この判断の上で決めたこと:

- キーのフィールドは個体・`Bool`・`Int`・`Nat` と、それらだけのレコード。列と `variant` は従来どおりキーにできない。
- `Int`・`Nat` を含むキーに `one`・`some` は書けない。`scope Int` の中の全キーに値が要ると読めば、`scope` を広げるだけで宣言の意味が変わるため。
- 値の集合が決まるレコード（フィールドが個体と `Bool` だけ）は、量化・`select`・`map`・`sum` の束縛と集合の式に使える。
- `scope Int` の外の整数を含むキーは `scope_exit`、`where` に反するキーは `Declarations` の違反。値のときの規則と同じ。
- JSON のキーは、レコードを宣言順・空白なしで書いた JSON の文字列。

範囲の `entity` をフィールドに持つレコードについて決めたこと:

- `entity Axis = 0..size - 1` と `data Cell = { x: Axis, y: Axis }` で、マスの集合は構成ごとに決まる。`one` のキー・量化・`map`・`#Cell` に使える。`where` は範囲のフィールドも比較できる。
- 範囲の外の整数を持つ値の保存は、範囲の型を直接保存したときと同じく `Declarations` の違反。`scope Int` の外の整数でも同じで、盤の端を越える手が `unknown` ではなく反例になる。
- 同じ遷移で別の `Int`・`Nat` が `scope Int` の外に出たら、`scope_exit` が先に決まる。どの検査器も範囲を調べる前に `scope Int` を調べる。
- 列の要素と `variant` のペイロードに範囲の型を直接書くことは、型エラーのまま。範囲のフィールドを持つ `data` は書ける。
- TLA+ には範囲の外の整数を並べた集合がないので、`scope Int` の検査は集合への所属ではなく、範囲のフィールドを除いた述語 `w_T(v)` に写す。rprob は書き込みの失敗を、範囲の外と `scope Int` の外に分けて返す。

確認した結果: 型検査の制限を外すだけでも正常なモデルは動いたが、参照評価器は `scope Int` の外のキーに、rprob は `where` に反するキーに、誤った `holds` を返した。どちらも、キーの列を範囲と宣言の検査に加えて直した。大きさ1と2の盤面・表・入れ子のキー・関係の演算子・範囲外のキーについて、手で求めた判定と深さに3つの検査器が一致する（rprob は計算したキーを対応外と答える）。SAT と `inductive` は対応外と答える。[検査器の試験](../idealis-check/tests/record_keys.rs) · [fixture](../../fixtures/record-keys/board.ideal) · [範囲の座標の fixture](../../fixtures/record-keys/grid.ideal)

範囲のフィールドは、フィールド・`where`・入れ子（`data`・列・`variant`）・関係の形・`scope Int` を乱数で組み合わせたモデルでも、参照評価器に explicit と rprob の判定と深さを突き合わせた。この突き合わせで、`Nat` のフィールドが負になり同時に範囲も破る値を、rprob が `Declarations` の違反と答える誤りが見つかり、直した。あわせて、始点が範囲の型の関係に `scope Int` の外の値を保存すると rprob だけが違反と答えていた #271 からの食い違いも、`scope_exit` にそろえた。

## 整数の割り算と余り `/`・`%`（#384）

書きたいモデル: 3枚ごとの合成（`copies / 3` と `copies % 3`）、数ラウンドごとの成長（`2 + round / 3`）、所持金からの利子（`gold / 5`）、偶数の判定。

困っていた点: 商は `#select(k: 1..8 | k * d <= n)` と倍数を数えて書いていた。範囲の上端が実際の商より小さいと、商が黙って頭打ちになり、検査器は誤った性質に `holds` を返す（`n` が9のとき `#select(k: 1..2 | k * 3 <= n)` は2）。余りは商をもう一度書いて引く。

判断（ユーザーの決定、2026-12-22）: `a / b` と `a % b` を足す。負の数は TLA+ の `\div` と同じく切り下げる。除数は正の定数に限る。

| 論点           | 採った案                   | 採らなかった案                                                                                                                    |
| -------------- | -------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| 負の数の丸め方 | 切り下げ                   | 0への丸め（Rust・Go・TypeScript と同じ）は、explicit の TLA+ と意味が変わる。負になりうる被除数の拒否は、切り下げで足りる式も断る |
| 除数           | 正の整数リテラルか `const` | 任意の式は、ゼロ除算の評価エラーが要る。値を固定しない `rel` は0も取りうる                                                        |
| SAT            | `division` として対応外    | Alloy の `div` は0に向かって丸め、ralloy は `div`・`rem` を SAT に符号化しない                                                    |

この判断の上で決めたこと:

- 結合の強さは `*` と同じで左結合。`//` は従来どおり注釈の始まり。
- `const` の値は、固定が出そろった後に構成ごとに調べる。0以下と、整数の計算だけで決まらない値（`k = max(…)` など）は、構成と `const` の名前を示すエラーにする。引数の範囲の式の除数も調べる。
- `derive` の引数は除数にできない。`derive third(n: Int) = n / 3` のように、除数ごとに書く。
- `inductive` は商を補助の整数 `q` として `b * q <= a < b * q + b` で表す。整数の範囲を限らずに答えるが、倍数であること自体（`n % 3 = 0` が保たれるか）は rusmt が決められず `budget` になる。

確認した結果: 変更前は、構文の試験が6件とも `unexpected character '/'` で失敗した。変更後は、-7 から 7 までを3で割った手書きの表に、参照評価器・explicit・rprob がリテラルと `const` の両方で `holds`、1行だけ誤らせた表に `violated` を返した。[検査器の試験](../idealis-check/tests/division.rs) · [構文の試験](../idealis-syntax/tests/division.rs) · [fixture](../../fixtures/division/growth.ideal)

## 文法ループの残りの判断（2026-12-21、ユーザーの決定）

[0172〜0175 のループ](../../evals/iterations/0175-ideal-grammar-loop-r3.md) でユーザーの判断に残した11点を、ユーザーが一つずつ決めた。数は `examples/` と `fixtures/` の `.ideal` を数えたもの（grep と perl による推定。実装時に解析器で数え直す）。

| 論点                                                 | 決定                                                                                                                          | 根拠                                                                                                              |
| ---------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| 二項関係の右の多重度の省略（`var r: A -> T`）        | 誤りにする。`one`・`lone`・`set` を選ぶよう案内する                                                                           | 省くと資料にない `one` になり、`init { no r }` で全問が `empty` になった。省略の使用は 0 件。1項は既に必須        |
| `implies` の連鎖（`p implies q implies r`）          | `iff` と同じく括弧を必須にする                                                                                                | `A implies B and B implies A` が `A implies ((B and B) implies A)` と読まれた。`p implies q and r`（135行）は残す |
| `init` で触れない `var`                              | 警告を出す。検査の結果と受け付ける形は変えない                                                                                | 自由な初期値は正当な機能。事故は書き忘れなので知らせれば足りる                                                    |
| `where` に反する値を作る手                           | 今のまま `Declarations` の違反として報告する                                                                                  | 暗黙に除くと guard の書き忘れが見えなくなる。含意の検査は費用が大きい                                             |
| 整数を包む `data` と整数リテラル                     | 期待する型が包んだ型の位置で、整数リテラルを包む（`Claim { paid: 2 }`、`claim.paid = 2`）。大小の比較と計算は `.value` のまま | 一番回数の多い `Amount(2)` を省き、`Amount` と `Fee` の区別は保つ                                                 |
| レコードの部分更新                                   | `claim with { refund: … }` の式を足す。意味は全体の作り直しと同じ                                                             | 式なので性質でも使え、`.` に意味を足さない                                                                        |
| `transition` の `let` の名前を `after(…)` の中で使う | 受け付ける。`let` の名前は手の前に決まった値で、`after(prev.load)` は `prev.after(load)` と同じ                               | 意味は1つに決まり、今は誤りなので既存の判定は変わらない                                                           |
| 1歩後の値の書き方                                    | `transition` の本体の `x'` を誤りにし、`after(x)` を案内する。`e.after(r)` は残す                                             | `x'` の使用は 0 件。`after(e)` が約294件、`e.after(r)` が10件                                                     |
| 同じ関係の別々の行の代入（`r[k1] = …`、`r[k2] = …`） | 許す。手の中でキーが重なれば `Declarations` の違反として報告し、後勝ちで上書きしない                                          | `where` の違反と同じく、黙って除かずに見せる                                                                      |
| つなぎ方で判定が決まる部品の性質の期待               | `instance left = Worker expect { OnlyFromInbox violated }` を足す。部品の中の `expect` と `config` の `expect` は残す         | 置き方を決める行に書け、根の性質の `expect` と書き方が重ならない                                                  |
| 部品の名前のドットと下線                             | ソースではドットだけにし、インスタンス名に下線が続く名前は誤りにして案内する。結果・ITF・CLI は下線のまま                     | ドットが106件、下線が0件                                                                                          |

実装（誤りにする4点）: 解析器が、右の多重度のない `A -> T`（`port` も同じ）、括弧のない `implies` の連鎖、`transition` の本体の `x'` を、書くべき形を示す誤りにする。構成の読み込みは、根のファイルが自分で宣言していない `インスタンス名_部品の名前` を誤りにする。`examples/`・`fixtures/` はすべて読み込めたままで（言語の核の試験と mutate の例の試験が全件を読む）、書き換えたのは試験の中の4か所（`mode'`・`fc.opened'`・`(left)'` と、乱数のモデル生成器が作る `transition` の条件の括弧）。

実装（`init` の警告）: 既定の検査は、`init` が一度も触れない `var` ごとに `init does not mention var x, so it starts at any value of its type` を標準エラーに書く。検査の結果と終了コードは変えない。`examples/`・`fixtures/` の352ファイルのうち警告が出たのは3つで、どれも自由な初期値を意図したもの（`crash-recovery` の2つの `saved`、`fixtures/rmodel/declared.ideal` の `waiting`）。

実装（`let` と `after`）: `transition` の本体で `let` の名前を含む `after(e)` は、`let` の名前を手の前の値のまま残し、ほかの部分を `after` で囲む形に下げる（`after(prev.load)` は `prev.after(load)` と同じ IR）。対応するのは結合・`+`・`-`・`&`・`#`・算術・フィールドで、それ以外の形（`max` など）は `name.after(r)` を案内する誤り。`writing5` の引き継ぎの参照モデルに足した2つの性質で、`prev.after(load)` と `after(prev.load)` の判定は参照評価器・explicit・SAT・rprob の4つとも同じだった。

実装（リテラルの包み）: 型検査が期待する型を渡す位置（レコードのフィールドの値、`var` への代入、`init` の `=`、`=`・`!=` の右辺）で、期待する型が数を包む `data` なら、整数リテラル `n` を `X(n)` に書き換える。書き換えた後の検査済みモデルは `X(n)` と書いたものと同じ。左辺のリテラル（`2 = claim.paid`）、負のリテラル、大小の比較と計算は対象外で、従来どおり `.value` を案内する誤り。

実装（`with` の式）: 構文は `expression "with" "{" sep_list( name ":" value, "," ) "}"` で、どの演算子よりも弱く結合する（`a + b with { … }` の左辺は `a + b`）。`with { … }` を足しても、公平性の `eventually P with { … }` は性質の名前の後なので読みは変わらない。型検査は `e with { f: v }` を、書かないフィールドを `e.f` とした `Type { … }` に書き換えてから検査する。検査済みのモデルに `with` は残らず、手で全体を書いたものと同じモデルになる。名前のないフィールドと同じフィールドを2回書いたものは誤り。`update` でフィールドに代入したときの案内も `write x = x with { f: value }` に変えた。

実装（`instance` の期待）: `instance NAME = MODEL [steps …] expect { 性質 判定, … }`。構成はその性質の名前（引数があれば閉じ括弧）の後に `expect 判定` を足した部品の写しを作るので、判定の検査はモデルの `expect` と同じになる。部品にない性質と、部品の中で `expect` を書いた性質への期待は誤り。`config` の `expect` は構成ごとの判定として残す。

実装（別々の行の代入）: 安い実装（書き換えだけ）では、右が `set` の関係のキーの重なりを違反として出せず、`one`・`lone` で値も同じ重なりも違反にならない。このため追加でユーザーに確かめ、次のように決めた（2026-12-22）。右が `one` か `lone` の関係だけ、同じブロックの `r[k1] = e1, r[k2] = e2` を1つの代入 `withoutKeys(r, k1 + k2) + k1 -> e1 + k2 -> e2` にまとめる。値が違う重なりは行が2つになり、宣言の多重度の検査が `Declarations` の違反として出す。値が同じ重なりは1行なので違反にしない。右が `set` の関係は従来どおり `assigned twice` の誤り。検査器には手を入れていない。行の値の中の `if` の分岐は、まとめた後の位置へ付け直す。

## 代理読み手の文法ループ 3周目とまとめ（0175）

[3周目](../../evals/iterations/0175-ideal-grammar-loop-r3.md) も3人とも 40/40。同じ関係の2行を別々に代入したときの `assigned twice` に、1つの代入で2行を変える形を添えた（3人）。計画どおり3周で打ち切った。3周で直したのは誤りのメッセージ8件と資料で、受け付ける形と意味は変えていない。判断に残した点: 部分更新の構文、包んだ数値へのリテラルの自動の包み、`let` の名前を `after(…)` の中で読むこと、キーの異なる2行の代入、構成なしで根に書く部品の性質の期待、二項関係の右の多重度の省略、`implies` と `and` の混在、`init` で触れない `var`、1歩の後の値の書き方、部品の名前の下線の形。

## 代理読み手の文法ループ 2周目（0174）

[2周目](../../evals/iterations/0174-ideal-grammar-loop-r2.md) も3人とも 40/40 で、課題中の誤りは 0 件。1周目の `expect` の案内で直せたと読み手が書いた。2人以上が挙げた次の3つを、受け付ける形を変えずにメッセージで直した: `update` の `x.f = …`（3人）、`where` の包んだ数値のフィールド（2人）、`transition` の `let` を `after(…)` の中で使う形（2人）。部分更新の構文（3人）、構成なしで根に書く部品の性質の期待（2人）、二項関係の右の多重度の省略を誤りにすること（1人、high）、`implies` と `and` の混在に括弧を求めること（1人、high）は、ユーザーの判断に残した。

## 代理読み手の文法ループ 1周目（0172・0173）

書きたいこと: 確定した文法を初見の読み手が書くとき、つまずく構文を減らす。[計画 0172](../../evals/plans/0172-ideal-grammar-loop.md) で、3人の代理読み手が `writing5` を書き、2人以上が挙げた文法のつまずきを分けた。3人とも 40/40 で、課題を書く途中の構文・型の誤りは 0 件だった。つまずきは、書いた後に読み手が自分の慣れた形を試して集めたもの。

この周で変えたもの（既存のモデルの意味と受け付ける形を変えない）:

- `transition T on inc expect holds { … }` と、本体の後ろの `expect` は、`expect` を名前の直後に書くと案内する（3人）。順序を自由にする案は採らなかった。同じことの書き方が増えるのを、3人とも別の点で挙げたため。
- `update { no x }` は `x = none` と書くと案内する（2人）。`update` で `no x` を受け付ける案は、条件と代入を同じ字面にするので採らなかった。
- 整数を包む `data` と整数の比較の型の誤りに、`.value` で読むか `A(n)` で作ると添える（3人）。整数リテラルを自動で包む案は、意味の違う読み方を足すので実装しなかった。
- `explain` は、モデルの波括弧の中の宣言の頭の誤りに、最上位の宣言の一覧ではなく、その宣言の規則を示す（2人）。
- `docs/grammar.md`: `where` の波括弧と `refinement` を定義し、`import`・`instance`・`connect` をモデルの前にも中にも書けることを EBNF に入れた（3人）。部品の名前はソースでドット、結果で下線と書いた（3人）。`export behavior` が単独の手かどうかを決めないことを書いた（3人）。チュートリアルの `record` を `data` に直した（2人）。

ユーザーの判断に残したもの（受け付ける形か意味を変える）:

- `where` に反する値を作る手を、除くか型の誤りにするか（2人、high）。今は手を除かず `Declarations` の違反になる（0157 で決めた意味）。
- 期待する型が包んだ型の位置で、整数リテラルを自動で包むか（3人）。
- 1歩の後の値の書き方（`x'`・`after(x)`・`e.after(x)`）を1つにするか（3人）。
- ソースの部品の名前を `east.head` に限り、`east_head` を誤りにするか（3人）。

## 言語の核と SAT の拡張（#323）

書きたいこと: 言語そのものが約束する範囲を、検査器ごとの部分集合と分けて示す。#323 のフィードバックは、reference・explicit・rprob・SAT・TLC が別々の部分集合を受け付け、どれが何を受け付けるかが `capabilities` に聞くまで分からないことを挙げた。

測定（2026-12-21、main）: `examples/` と `fixtures/` で単独で読み込めるモデルを、構成を持つものは構成ごとにして、4つの検査器の `supports` を問いごとに調べた。拒否の理由は次のとおり。

- `explicit` は値を具体化する上限（大きさ）だけ。
- `reference` は時相の性質だけ。
- `rprob` は空でないと示されていない `choose` と原子数の上限だけ。
- `sat` は列と payload を持つ variant、record、`until`・`unless` 以外の時相の性質、`deadlock`、`max`・`min`、`select`、`choose`、宣言数・原子数・整数の幅の上限。
- 引数の範囲が `scope Int` の外の整数を含みうるモデル（#321）は4つとも拒否する。

フィードバックの時点で SAT の拒否の最多だった整数（101 モデル）は、今は整数の幅の上限を超える1モデルだけになっていた。

判断: 核は型検査を通ったモデルのすべてとし、`explicit`・`reference`・`rprob` が答える範囲を核の約束として書く。`sat` は原子と関係の断片への拡張として、断片の外の構成を列挙する。[言語の核と検査器の拡張](../../docs/language-core.md)に表を置き、回帰試験が、表にない拒否と、どのモデルにも当たらなくなった表の行を失敗にする。検査器の対応を変えたら文書も直すことになる。

フィードバックは「空でない `choose` を言語の規則として書く」ことも提案した。型の規則にはしなかった。空になりうる `choose` を型検査で拒否すると、評価エラーを確かめるモデル（`fixtures/choose/empty-update.ideal` など）が書けなくなる。空の集合からの `choose` は評価エラーで、`rprob` と SAT は空でないと示された場合だけ答える、という核の規則として書いた。`examples/` に該当するモデルはなく、該当は `fixtures/choose/` の 14 ファイルだけだった。

確認: 表から SAT の `deadlock` の行を外すと、`fixtures/choose/deadlock-unless.ideal` などを挙げて試験が失敗した。

構成ごとに測ったことで、`config` を持つモデルの構成を選ぶ前の素のモデルで、`reference` の `supports` が panic することが分かった（`crates/idealis-semantics/src/reference.rs:155`、範囲のない sig の大きさを引く）。CLI は構成の選択を求めて止まるので利用者の経路にはなかったが、ライブラリから呼ぶと起きた。4つの検査器の `supports` が、範囲のない sig を持つモデルを `no scope for X: choose a config` で拒否するようにした。

## 文法を確定する: 旧い綴りを誤りにする（#323、#326）

書きたいモデル: 同じものを一つの綴りでだけ書く。[綴りの調査](#同じものの綴りと入力形式の調査326)で `entity` と `data` を残すと決めたが、`sig X` と `record X { … }` も同じ意味で読み続けていたので、読み手は2つの綴りを覚える必要があった。

判断: 文法を確定させる方針の一つとして、旧い形は誤りにする（ユーザーの判断、2026-12-20）。旧い形で書いた記録の読み方は、波括弧を必須にしたとき（[モデルを `model 名前 { … }` で囲む](#モデルを-model-名前----で囲む)）と同じく、解析器のフラグではなく書き換えのコマンドにする。

この判断の上で決めたこと:

- 解析器は宣言の位置の `sig` と `record` を構文エラーにし、今の綴りと `idealis-check upgrade FILE` を案内する。`sig` と `record` は予約語のまま残し、名前には使えない。
- `upgrade-header` を `upgrade` に広げた（旧名も同じコマンドとして残す）。波括弧の追加に加えて、`sig X` を `entity X` に、`record X {` を `data X = {` にする。後者は同じ幅なので、その行のほかの位置は変わらない。`sig` は `entity` に3文字伸びるので、その行の後ろの列がずれる。コメントと文字列の中は変えない。
- 後段のエラーメッセージも `entity` の語にした（`entity Month = lo..hi needs a scope Int = lo..hi`、`unknown entity X`、`data X has no fields`）。綴りの調査の時点では、どちらで書いたかを宣言ごとに持たないので `sig` の語のまま残していた。
- Rust の試験に埋め込んだモデル（52 ファイル）、`fixtures/bindings` の2ファイル、生成器、文書の現行の説明を書き換えた。Alloy の `sig`（`ralloy`、Alloy への出力、playground の Alloy の例）は対象外。`evals/experiments/` の入力は結果を見る前に固定した条件なので書き換えず、読む試験が `upgrade` を通す。
- 拡張子の `.model` も誤りにした（`the .model extension is no longer read; rename the file to .ideal`）。単独のファイルと、プロジェクトの断片の両方で拒否する。`examples/`・`fixtures/`・`spec/models` の 39 ファイルを `.ideal` に改名し、試験・文書・`evals/experiments/` のスクリプトの参照を書き換えた。`evals/` の記録と実験の入力は改名しない。

確認した結果: [変換の試験](../idealis-check/tests/upgrade.rs)で、旧い綴りのモデルが構文エラーになり、`upgrade` の出力が今の綴りだけを変えたものと一致し、その出力が検査を通り、今の綴りのファイルを変えないことを確かめた。[構文テスト](tests/entity.rs)で、エラーが今の綴りとコマンドを示すことを確かめた。

JSON の構成も誤りにした。`.project.json`・`.rmodel.json`・`.component.json` は「JSON projects and component descriptors are no longer read」と、`.ideal` の `import`・`export model`・`instance`・`connect` で書くことを案内する。`component` コマンドも同じ理由で誤りにした。

- examples の16の JSON は同じ構成の `.ideal` があった（計画 0164 の書き直しで判定の一致を確かめていた）ので削除した。`.ideal` がなかった3つ（`fixtures/includes/alternatives/dispatch.project.json`、`fixtures/rcheck/linked/{raft,withdrawal}/project.rmodel.json`）は `import` だけの構成にした。`dispatch` の `exports` は、モデルの中の `export behavior write` に置き換えた。
- JSON からしか読まない本体（`@name` で書いた12ファイル）と、`@name` を名前空間に置き換える処理（`component_slots`）を削除した。`@` は構成の部品では使わない。
- JSON にあって構成にない機能が2つある。構成の `domains` は仕様（`specification`）の `domain` から読むので、JSON の `domains` は書き換え先がある。空の `exports`（公開する操作がないことの明示）は構成に書く方法がなく、`--public` は `export behavior` がないモデルを誤りにする。必要になれば構文を足す。
- 構成の `localization` が `"pt-BR"` のような地域つきの言語タグを読めなかった（引用符ごと読むか、`pt`・`-`・`BR` に分かれた）。文字列で書いたタグを読むようにした。
- Studio は JSON を解析して構成のファイルと接続を得ていた。代わりに検査器の `outline` が、構成の読むファイル、仕様と辞書、インスタンスごとのファイルと接続したポートを返す。
- 公開パッケージの別名 `./patterns/models/*.model` と `browser/project.rmodel.json`・`object-store/project.rmodel.json` を削除した。既定のモデルは `model.project.ideal` にした。
- JSON の構成と `.ideal` の構成の出力を比べていた `rewritten_compositions` の試験は、比べる相手がなくなったので削除した。JSON の構成を書いていた Rust の試験（14ファイル）は `.ideal` の構成に書き換え、同じエラーと位置を確かめた（位置は `export model` の行の分だけずれる）。

仕様と語彙は `.spec.ideal` のファイルに書く（ユーザーの判断、2026-12-20）。モデルの文法には状態・操作・性質だけを残し、仕様の層はモデルを参照する別のファイルの種類にする。

- 仕様の読み込み（`spec-check`・`law-check`・`traceability`・`spec-index` など）と辞書の読み込みは、`.ideal` で終わる名前のうち `.spec.ideal` でないものを「a specification or vocabulary is a .spec.ideal file; rename it」で拒否する。仕様の `import` も `.spec.ideal` だけを受け付ける。JSON と Pkl の仕様はそのまま読む。
- モデルの読み込みは `.spec.ideal` を「a .spec.ideal file is a specification or vocabulary, not a model; spec-check reads it」で拒否する。解析器は先頭が `specification` か `vocabulary` のモデルを、`.spec.ideal` に書くよう案内して誤りにする。
- 6つのファイルを改名した: `spec/toolchain.spec.ideal`、`fixtures/law-examples/library/library.spec.ideal`、`library-membership/dictionary.spec.ideal`、`worker-microblog/{model,delivery,public}.spec.ideal`。`worker-microblog/spec.ideal` は構成の `model.project.ideal` と組にするため `model.spec.ideal` にした。Studio は構成と同じ語幹の `.spec.ideal`（`model.project.ideal` なら `model.spec.ideal`）を探す。
- 生成する `spec/*.json` と `dictionary.spec.json` は変わらないことを `spec_check -- --write` で確かめた。

仕様からモデルへの参照を一方向にした（ユーザーの判断、2026-12-20）。モデルの中の `term … for`・`belongs_to`・`rule` は仕様の層への参照で、構成の `specification =`・`dictionary =` も同じ向きだった。両方向に参照があると、食い違いを報告する診断（`membership drift`、辞書の束縛の照合）が別に必要になり、どちらのファイルを直すかがファイルからは決まらなかった。

- モデルの `rule` は「a rule belongs to the specification」、`term … for` は「a term binding belongs to the specification」と用語の `model = [{ path, name }]` を、`belongs_to` は仕様のコンテキストの `models` を示す構文エラーにした。語は予約語のまま残す。IR の `term_bindings`、解析器の `context_memberships`・`term_locations`、モデルの `rules`、仕様の読み込みがモデルから規則を集める処理を削除した。
- 構成の `specification =`・`dictionary =` は、仕様がモデルを指し `--spec` で渡すよう案内するエラーにした。`generate MODEL source-view` は `--spec FILE` を受け取り、`generate MODEL dictionary` は `--spec FILE` を必須にした。`spec-index` は `facade` の構成に、`spec-check`・`traceability` は `integration` の claim に、その仕様のドメインを当てる。構成の `localization` は残し、仕様を渡したときに仕様の文へも当てる。
- 用語の `model` の参照は作業ディレクトリからの相対パスで、claim と同じ。部品のファイルを指すと、その部品のインスタンスごとに接続後の名前（`library_everBorrowed`）になる。宣言がない、または種類が違うと `generate dictionary` が誤りにする。以前はモデルを読むたびに照合していた。
- examples の束縛 12 件（library-membership の4件、worker-microblog の8件）を仕様と語彙の `model` に移し、`belongs_to` 6件を削除した。`generate dictionary` の `targets`（`active-member=activeMembers`、`known-active-member=knownActiveMembers`、`loan-record=library_everBorrowed`）、`source-view` の `contextMemberships`、`spec-check` の `integration` が5つの境界コンテキストで `matched` になることを、移したあとに確かめた。

正規の文法を [`.ideal` の文法](../../docs/grammar.md) に EBNF で書いた（2026-12-21）。ファイルの種類（モデル、構成、仕様）、宣言、操作、性質、探索の範囲と構成、条件と式、仕様と語彙、誤りにする綴りを並べる。結合の強さは CHEATSHEET の表を正本として参照し、EBNF は形だけを示す。解析器の予約語・宣言の先頭の語・共有できる型の語と、構成の読み込みが文の先頭として読む語が、すべて文法の文書に `"語"` の形で現れることを、2つの単体試験が確かめる（語を1つ消すとその語を挙げて失敗することを確かめた）。

`with { … }` の公平性の項目だけが、カンマを誤りにする特例だった。ほかのブロック（`guard`・`update`・`init` など）と同じく、空白・改行・カンマのどれで区切ってもよく、末尾のカンマも受け付けるようにした。カンマを2つ続けることと、先頭のカンマは誤り。`explain` の `fairness-separator`（カンマを空白に直す提案）は、カンマが誤りでなくなったので削除した。[公平性の項目の試験](../idealis-syntax/tests/fairness_items.rs)

`docs/kernel-semantics.md` の「文法はまだ決めない」を文法の文書への参照にし、`record` の例を `data` に、時相の性質に `unless`・`until` を、詳細化（`refines`）の意味と、仕様がモデルを参照する向きを足した。未決の項目から詳細化を除いた。

残した作業: `evals/experiments/` の JSON を読むスクリプトは、結果を記録した時点の入力として残す。

## モデル間の refinement（#323）

書きたいモデル: 1つのモデルを部品に分けた、または状態を細かくした詳細モデルが、元の抽象モデルと同じ振る舞いをすることを確かめる。これまでは構成ごとに判定を比べていたが、判定が同じでも振る舞いが同じとは限らない。`conform` はモデルと実装、`observation-pair` は2つの経路を比べるもので、モデルとモデルを比べる手段がなかった。

比べた案:

- A モデルの中に `refines Job { phase = … }` のような宣言と写像を書く新しい構文。TLA+ の `INSTANCE … WITH` に近い。
- B 構文は足さず、写像を詳細モデルの `derive` で書き、`idealis-check refines 詳細 抽象` で検査する。抽象モデルの各変数を、詳細モデルの同名の変数か引数のない `derive` で読む。#310 の `conform_observed` の観測と同じ規則になる。
- C 抽象モデルを詳細モデルの中に `instance` として置き、`connect` で写像する。部品の仕組みを使い回せるが、抽象モデルの手が合成の手として探索に加わり、比べたい2つの遷移系が1つに混ざる。

判断基準は、新しい規則を増やさないこと、#323 が求めた「モデル対モデルとモデル対実装で同じ宣言を使う」こと、抽象モデルを別ファイルのまま変えずに使えること。B にした。写像は既存の `derive` で書けるので文法も検査済みモデルも変わらず、実装との照合で書いた `derive` をそのまま使える。A は写像のための式の位置と名前解決の規則が新たに要る。C は上の理由で採らなかった。

この判断の上で決めたこと:

- 安全性の refinement だけを検査する。詳細モデルの到達可能な初期状態が抽象モデルの初期状態であり、各手が抽象モデルの手か、抽象変数を変えない足踏みであること。抽象モデルの公平性が約束する進行と、抽象モデルの性質は検査しない。
- 個体は名前で対応させる。両方のモデルが共有する sort を宣言する。二項関係の値で、抽象モデルの sort にないキーを持つ詳細モデルの状態は、比べると値から落ちて一致してしまうので error にする。
- 抽象モデルの構成は、構成の関係の値が詳細モデルの構成と同じものを選ぶ。`--config` は詳細モデル、`--abstract-config` は抽象モデルの構成を選ぶ。抽象モデルの構成を選ばなければ、すべての構成が候補になる。
- 違反は、詳細モデルの構成と手の列に、抽象変数の値を抽象モデルの JSON の形で添える。
- 同名の変数を別の意味で使っている場合は、詳細モデルの側で名前を変える。名前の対応表を CLI に渡す案は、まだ必要な例がないので入れていない。

確認した結果: [試験](../idealis-check/tests/refines.rs) で、Idle を2つに分けて試行回数を数える詳細モデルが抽象モデルを refine し、分けた手が `(stutter)` に、ほかの手が抽象モデルの手に対応する。抽象モデルにない手（Queued から Over）と初期状態は違反になり、経路と前後の抽象変数を返す。`fixtures/composition/counters` の2つの counter の合成が、出力 `o`・`p` だけを持つ平らなモデルを refine する。試験を書くときは counter が最初の要求に 1 を返すと想定していたが、実際は数える前の 0 を返し、`refines` がこの想定違いを違反として示した。初期状態の検査を外す変更、または足踏みでない手を足踏み扱いにする変更をすると、試験が失敗する。

## 条件が続く間を書く `unless` と `until`（#323）

書きたいモデル: 「待ち状態は、処理されるか破棄されるまで続く」。これまでは、前件が成り立ったことを記録するゴースト変数を各操作で更新し、`transition` の性質で各手を判定していた。#312 の `x'` で記録はしやすくなったが、ゴースト変数そのものは残る。

比べた案: A 弱い until だけ（`[](A => (P W Q))`、安全性）、B 強い until だけ（`[](A => (P U Q))`、終わりの条件が来ることも求める）、C 両方を別の語にする。C にした（ユーザーの判断、2026-12-19）。`unless` を弱い until、`until` を強い until とする。LTL の `W` を unless と読む慣習に合わせた。`leads_to` と同じく前件を取り、`unless 名前 { 前件 } { 続く条件 } { 終わりの条件 }` と書く。前件を取らない形（初期状態でだけ判定する LTL の `P U Q`）は、使う場面が少ないので入れなかった。

この判断の上で決めたこと:

- 前件が成り立つ状態そのものも数える。その状態で終わりの条件が成り立てば何も求めず、成り立たなければ続く条件を求める。`P W Q` を前件の状態で評価する LTL の意味と同じ。
- `until` は `unless` と `leads_to { 前件 } { 終わりの条件 }` の連言。公平性は `leads_to` と同じく `with` かモデルの `fairness` を読む。`unless` は安全性なので公平性を読まないが、`with` を書いても誤りにはしない。
- explicit は、その問いの TLA+ にだけ監視の変数 `idealis_until` を足す。監視は手の前の状態だけを読む更新で、前件が前の状態までに成り立ち、それ以降（その状態を含む）に終わりの条件が来ていない引数の組を持つ。ある状態で組が待つのは、監視にあるか前件が成り立ち、かつ終わりの条件が成り立たないとき。各操作の本体と足踏みの手が監視を更新するので、反例の手は操作ごとの名前のまま。公平性の `WF`・`SF` の添字はモデルの変数だけにしたので、監視だけが変わる手は操作が起きたと数えない（「状態を変えない1歩は数えない」規則のまま）。`[][Next]_` の添字には監視を含め、足踏みで監視が勝手に変わらないようにした。ほかの問いの TLA+ と状態数は変わらない。
- `unless` は不変条件として検査し、反例は有限の経路で深さを返す（`witness` の `trace` に `loopStart` がない）。`until` の反例は lasso。`witness` は監視の値を落としてから、手を参照評価器で再生する。
- ゴースト変数を検査済みモデルに足して全検査器に答えさせる案は、変数が状態・生成した束縛・`conform` に現れ、ほかの性質の公平性の判定（状態を変える手かどうか）も変えるので採らなかった。検査器ごとに監視を持たせる。
- rprob は到達グラフの節点と「待ちが開いているか」の組で幅優先に探し、待ちが開いていて続く条件が偽の状態までの最短の有限の経路を返す。`until` はそれがなければ `leads_to` の形の探索に進む。そのため `until` の安全性の側の違反を、explicit は lasso、rprob は有限の経路で返す。
- SAT は ralloy の Alloy 6 の `until`（#203）で `always { 前件 implies ((valid implies 続く条件) until 終わりの条件) }` と書き、`unless` は `… or always (valid implies 続く条件)` を足す。Alloy のトレースは足踏みを続けられるが、操作が有効かを表す式がないので公平性は書けない。答えるのは `unless` と、公平性のない `until` だけ。ほかは `the SAT lowering does not compile fairness`。網羅は `steps` までの bounded。
- 参照評価器は状態の性質だけを調べるので、時相の性質と同じく対応外のまま。rprob・SAT・外部の検査器の反例は、参照意味論が経路を再生して確かめる。`loopStart` のない有限の経路は、`until` と `unless` の安全性の違反としてだけ受け付ける。lasso は、ループを2周した経路で安全性の違反を探し、なければ `until` の `leads_to` の違反を調べる。
- `deadlock 名前 unless { … }` の `unless` はそのまま。宣言の先頭の `unless` の後には名前が、`deadlock` の `unless` の後には `{` が来るので、`rule` の中と部品の宣言の走査はこれで見分ける。

確認した結果: [試験](../idealis-check/tests/until.rs) で、`drop` が待ちを処理せずに終える `unless` は深さ2で `violated` で反例が `request, drop`、終わりの条件に `Dropped` を含めれば `holds`、前件の状態で続く条件が偽なら深さ1で `violated`、前件の状態で終わりの条件が成り立てば `holds` になる。同じ条件の `until` は `with { weak serve }` で `holds`、`with {}` で待ち続ける lasso の `violated`。引数ごとの待ちでは、別の利用者が処理されても待ちは終わらない。rprob はすべての問いで explicit と同じ判定を返し、試験のすべての `unless` で反例の深さも一致した。SAT は `unless` と `with {}` の `until` に bounded で同じ判定を返す。外部の検査器の返答では、`request, drop` の有限の経路が `WaitsUntilServed` の反例として深さ2で確かめられ、`WaitsUntilDone` では `does not violate`、ふつうの `leads_to` では `requires loopStart` で退けられた。検証器の「続く条件が偽」の判定を外すと、これらの試験が失敗した。部品の中の `unless` は名前空間つきの問いになり、`rule` の中で `deadlock … unless` の後に `unless` の性質を書ける。

## キーごとに関係を組み立てる `map(k: K | e)`（#318）

書きたいモデル: 各キーの行を場合分けで作り直す。

```text
model Board {
  enum Worker = W1 | W2
  enum Task = T1 | T2
  var assigned: Worker -> set Task
  init { no assigned }
  behavior finish(t: Task) {
    update { assigned = map(w: Worker | w.assigned - t) }
  }
}
```

困っていた点: TLA+ の `[k \in K |-> e]` に当たる形がなく、値の側の結合で行を除いていた（`cb - cb.m -> m`）。結合を逆向き（`m.cb`）に書いても型検査を通った。

判断: `map(k: K | e)` を足す（ユーザーの判断、2026-12-19）。`K` は atom の sort か atom の集合の式で、`e` は `k` を束縛して評価する値の集合。結果は、`K` の各キー `k` と `e` の各値 `v` の行 `k -> v` からなる二項関係。`e` が空のキーには行を作らず、`K` の外のキーにも行を作らない。`select` と同じ検査器（参照評価器・明示検査器・rprob）に対応させ、Alloy への変換は `map(k: K | e) has no Alloy lowering` と答える（ユーザーの判断、2026-12-19）。

この判断の上で決めたこと:

- 型: `K` は `sum` と同じく atom の sort か atom の集合でなければ型エラー。`e` が値の集合でない（二項関係や `none`）なら「map needs a set of values for each key」の型エラー。結果の型は、`K` の sort と `e` の値の sort の組。
- TLA+ では `UNION {{<<k, y>> : y \in e} : k \in K}` に変換する。rprob は sort の atom ごとに「`K` に含まれれば `k -> e`、含まれなければ空」を作り、その和を取る。
- 値が整数の `map`（`map(w: Worker | #w.assigned)`）は参照評価器と明示検査器で検査できる。rprob は整数を値に持つ関係を扱わないので、`map` を使わずに書いた同じ式と同じ理由で断る。
- 確かめたこと: `map` で書いたモデルと手で展開したモデルを、参照評価器・明示検査器・rprob で検査し、判定が一致した。空の値と定義域の外のキーに行がないことも、同じ 3 つの検査器で確かめた。[回帰試験](../idealis-check/tests/map.rs)
- #318 の3つ目の案（`r ++ k -> e` の lint）は、行の代入 `r[k] = e` と同時に型エラーとして入っている。値が `set` の関係 `r` に、空でないと示されていない `e` で `++` すると、`r[k] = e` を書くよう求める。

## モデルを `model 名前 { … }` で囲む

書きたいモデル: 部品と同じく、モデルの範囲を波括弧で示す。

```text
enum Light = Red | Green

model Switch {
  var lamp: one Light
  init { lamp = Red }
}
```

困っていた点: 根のモデルは `model 名前` の1行から次の `model` の行かファイルの終わりまでで、部品の `export model 名前 { … }` と書き方が違った。1つのファイルに複数のモデルを書くと（#248）、境界は次の `model` の行でしか分からず、モデルの間に置いたコメントや宣言がどちらに属するかも見た目では分からなかった。

判断: モデルは `model 名前 { … }` と書き、宣言を波括弧の中に置く（ユーザーの判断、2026-12-18）。波括弧のない `model 名前` は構文エラーにして、`model 名前 { … }` の形を示す。旧い形を読む経路は通常の解析には残さず、`evals/` の記録のように書き換えられない入力を読むときだけ使う（ユーザーの判断、2026-12-18）。

この判断の上で決めたこと:

- 解析器は、`model 名前 {` と対応する `}` を確かめて外してから、これまでどおり宣言を読む。閉じ括弧の後に字句があれば構文エラー。共有する型は従来どおり最初の `model` より前に書き、波括弧の外に置く。
- 旧い形の読み方は、解析器のフラグではなく `idealis-check upgrade-header` という書き換えにした。既定では、ヘッダの行末に ` {`、次のモデルの前かファイルの終わりに `}` を足すだけで、ほかの文字の行と列を変えない。記録の診断の位置と比べられる。`--indent` は宣言を2文字字下げし、repo のファイルの移行に使った。
- 部品の組み立て（composition）・JSON のプロジェクト・部品の記述子は、複数の断片を連結してから解析器に渡す。根のモデルの断片の後に部品のインスタンスや取り込んだファイルが続くので、根の閉じ括弧を同じ幅の空白に置き換え、連結したテキストの末尾に `}` を置く。位置の対応は変わらない。composition は根のモデルの波括弧の中を最上位として読み、`import`・`instance`・`connect` を認識する。
- 移行は `evals/`・archive・vendor を除く `.ideal`・`.model` 378 ファイル（309 を書き換え）、Rust の試験に埋め込んだモデル、文書のコードブロックに行った。
- 字下げは `idealis-check fmt` で揃える（ユーザーの判断、2026-12-18）。括弧の中の行は、その括弧を開いた行から2文字下げる。閉じ括弧で始まる行は、閉じる最初の括弧を開いた行の位置に置く。式の続きの行は、演算子・`then`・`else`・`with`・`{` で始まるか、前の行が演算子や `:` で終わる行で、書いた人が文の最初の行より深く下げたものに限る。それらは文の最初の行との差を保つので、`if … then` の並べ方のように揃えて書いた式はそのまま残る。`"""` の中の行は変えない。整形の前後で字句の列が同じことを確かめ、違えば書き換えない。`just ideal-fmt-check` がずれた `.ideal`・`.model` を報告し、`idealis-check-test` から実行する。Rust の試験のリテラルのうち、行継続（`\n\`）で書いたものは継続行の先頭の空白を Rust が捨てるため整形の対象外にした。

## 同じものの綴りと入力形式の調査（#326）

困っていた点: #323 の「過剰なもの」の1で、同じものに複数の綴りと入力形式があると指摘された。綴りごとに、意味が本当に同じか、どちらを残すか、どう移行するかを、実装と例の数から調べた。数は `examples/`・`fixtures/`・`evals/experiments/` などの `*.ideal`・`*.model` の行頭の宣言で、`evals/runs/` は別に数えた。`evals/runs/` の記録は編集せず replay が読み続けるので、どの綴りも読めなくすることはできず、移行は警告と書き換えに限る。

| 組                                    | 使用数（現行 / runs）                 | 実装での違い                                                                                                                                                                                | 判定                                                       |
| ------------------------------------- | ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| `sig X` と `entity X`                 | sig 71 / 692、entity 8 / 4            | `entity` だけが説明（`"…"`・`description = …`）を取り、`sig` だけが範囲の型（`= lo..hi`）になれた。それ以外は同じ sort（参照評価器・Alloy・TLA+ で同じ意味、[構文テスト](tests/entity.rs)） | 同じ意味にし、`entity` を残す（下記）                      |
| `record X { … }` と `data X = { … }`  | record 37 / 57、`data … = {` 9 / 51   | 検査の意味は同じレコード。`data` だけが `where` を取り、TypeScript の生成型に `$data` の brand が付く。IR の `data` が `"record"` になる                                                    | `data` を残す（下記）                                      |
| `enum E = A \| B` と `sig S { A, B }` | enum 544 / 573、名前付きの sig 22 / 0 | 名前付きの sig は個体数（`scope S = 3`）を持ち、名前のない個体を足せる。enum は個体数を持たない                                                                                             | 両方残す。違う意味                                         |
| `type X = A + B` と `data X = Base`   | type 14 / 69、`data … = 型` 15 / 59   | `type` は別名ではなく sort の和（所属する個体が各型の和）。`data X = Nat` は `value` フィールドを1つ持つ新しい名前の型                                                                      | 両方残す。違う意味。Issue の表の「別名か」という前提は誤り |

入力形式:

| 形式                        | 書く人 | `.ideal` で書けるか                                                                                                                                                                                                       | 判定                                                                                                                                                 |
| --------------------------- | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| `.model`（44、runs に多数） | 人     | 同じ言語の旧拡張子。読み込みは `.ideal` と同じ経路（`project.rs` の `"ideal" \| "model"`）                                                                                                                                | 新規には使わない。runs の replay のため読み込みは残す                                                                                                |
| `.rmodel.json`（2）         | 人     | 中身は `.project.json` と同じ `{"fragments": […]}`                                                                                                                                                                        | `project.json` へ改名できる。読み込みは残す                                                                                                          |
| `.project.json`（28）       | 人     | `import`・`instance`・`connect`・`export behavior`・`specification = …` で書ける（CHEATSHEET は既に旧形式と記載）。`worker-locks` は同じ構成を `.project.ideal` と `.project.json` の両方で持つ                           | 新規には使わない。`domains` と `Instance` 形式（部品宣言のない断片の名前空間化）が `.ideal` で同じ結果になるかは、例ごとの変換と判定の比較で確かめる |
| `.component.json`（36）     | 人     | `export model 名前 { port … }` で書ける                                                                                                                                                                                   | `.project.json` と同じ扱い                                                                                                                           |
| `.pkl`（35）                | 人     | `spec/idealis.pkl` は用語集の生成元（`docs/glossary.md`）で、モデルの入力ではない。`impact --spec` などの仕様は `.ideal` も JSON も読む（`read_spec_at`）。`evals/experiments/surface-languages/pkl` は表層言語の比較実験 | 言語の入力形式ではない。整理の対象外                                                                                                                 |

`sig` と `entity` の判断: `entity` は業務の読み手に向けて導入した語で（[個体を `entity` で宣言する](#個体を-entity-で宣言し用語の説明を添える)）、`sig` は Alloy の語なので、どちらを残すかを製品の判断として先に保留し、2つの語の違いをなくした。そのうえで `entity` を残すと決めた（ユーザーの判断、2026-12-17）。`sig` は `evals/runs/` の replay が読むので、旧い綴りとして読み続ける。`examples/`・`fixtures/`・`spec/models` の `sig` の宣言 62 行（47 ファイル）は `entity` に書き換え、CHEATSHEET は `entity` だけを案内する。`evals/experiments/` の入力は結果を見る前に固定した条件なので書き換えない。`sig` も説明を取り、`entity` も範囲の型になる。範囲の型は生成するバインディングを持たず説明の置き場がないので、説明付きの範囲の型は `a range sort takes no description` の構文エラーにした。

変更で読み方が変わりうる箇所が一つあった。モデルの説明 `description = { … }` も宣言の先頭に書けるので、`sig Account` の次の行の `description = …` は、変更前はモデルの説明、`sig` が説明を取るとそのまま sort の説明として読まれる。sort の `description` は名前と同じ行から始まるときだけ sort の説明とし、次の行以降ならモデルの説明として読む。`entity` も同じ規則にした。`entity` の説明を次の行に書いた例は、runs を含めて 0 件だった。

`record` と `data` の判断: `data X = { … }` へ寄せると、`record` の 37 件の TypeScript 型に brand が付き、生成した decoder を通さない値を渡せなくなる。`record` へ寄せて `where` を許すと、brand を付けるかどうかを `where` の有無で決める規則が新たに要り、`where` のない `data … = {` の 9 件は brand を失う。どちらも生成コードの利用者に見える変更なので、選ぶ前に brand の要否を決める。 そのうえで `data` を残すと決めた（ユーザーの判断、2026-12-17）。`record X { … }` は `data X = { … }` の旧い綴りとし、`where` も取る。どちらで書いても IR の `data` は `"record"` になり、TypeScript の生成型に brand が付く。`examples/`・`fixtures/`・`spec/models` の `record` の宣言 37 行（34 ファイル）を書き換え、`verdicts.py compare` で判定・網羅・診断・IR のハッシュの差分が 0 件だった。生成済みの TypeScript のうち `withdrawal.ts` に brand が付いた。

残した作業:

- 旧い綴りと旧形式の非推奨警告。`entity` は予約語ではなく `var entity` や語彙の `kind = entity` にも現れるので、字句の走査ではなく解析器が宣言として読んだ位置から出す。断片の位置への戻し方は構成の既存の経路を使う。
- 解析器の後段のエラーメッセージ（`sig Month = lo..hi needs a scope Int = lo..hi` など）は `sig` の語のまま。どちらの語で書いたかを宣言ごとに持たないため。
- `.project.json`・`.component.json` の例を `.ideal` に変換し、判定の一致を確かめる。

確認した結果: [構文テスト](tests/entity.rs) で、説明付きの `sig` が `entity` と同じ説明・翻訳・Rust と TypeScript の生成物になり、名前付きの個体と説明を併せて書け、`entity` の範囲の型が `sig` と同じ参照評価器の答えになり、説明付きの範囲の型を拒否し、`sig`・`entity` の次の行の `description` がモデルの説明になる。

## 取り込んだ操作が代入した値を `x'` で読む（#312）

書きたいモデル: 部品 `Machine` の `step` が `phase` を 1 から 2 に進めた手で、根のゴースト変数 `reached` を立てる（`behavior step(ok: Bool) includes m.step(ok) { update { reached = if { m.phase = 2 } then true else reached } }`）。根の `update` は手の前の状態を読むので、`phase` を 2 にする手では `m.phase` がまだ 1 で、`reached` は立たない。`PhaseTwo` は深さ2で `reachable` なのに `Reached` は `unreachable` だった。回避策は部品の分岐条件を根に書き写すか、次の手で記録するかで、前者は部品の論理を重複させ、後者はゴースト変数が部品と1手ずれる。

比べた案: A `after(m.phase)`、B `m.phase'`、C 性質の側の過去の述語 `once { m.phase = 2 }`。B にした（ユーザーの判断、2026-12-18）。TLA+ の `reached' = IF m_phase' = 2 …` と同じ書き方で、新しい語が要らない。C はゴースト変数そのものを不要にするが、検査器ごとに履歴を状態に足す新しい種類の性質なので、`until` と合わせて別に扱う。

この判断の上で決めたこと:

- `x'` は、取り込む側の操作が自分の `update` の右辺で、取り込んだ操作が代入する変数にだけ書ける。取り込んだ更新は手の前の状態だけを読むので、取り込む側の代入に依存せず、評価の順序に迷いがない。取り込んだ操作が代入しない変数（変わらないので値は `x` と同じ）や、取り込みのない操作の `x'` は `x' reads x after the step, but no included behavior assigns it` のエラーにした。変わらない変数の `x'` を `x` と読む案は、書き手が取り込みの代入を誤解していても黙って通るため採らなかった。
- 展開で、`x'` を取り込んだ更新の式で置き換える。検査済みモデルと IR には `x'` が残らず、参照評価器・explicit・rprob・SAT・生成コードは変更なしで答える。選択肢ごとに展開するので、選択肢によって代入する変数が違えば、代入しない選択肢でエラーになる。
- `update` の中の `before(…)`・`after(…)` は、`x'` を案内する構文エラーにした。同じ意味の綴りを2つ持たないため（#326）。`guard`・`let` の `x'` は従来どおり型エラー。
- 置き換えた式の中の `if` は、取り込んだ操作の分岐として、置き換える前と同じく1回ずつ `coverage` に出る。

確認した結果: 変更前は [回帰試験](../idealis-check/tests/primed_includes.rs) が `before, after and prime are only allowed in a transition property` の型エラーで失敗した。変更後は、`m.phase'` で書いた版と部品の条件を根に書き写した版が、参照評価器・explicit・rprob の判定・網羅・深さと SAT の `unsupported` の理由で一致した。`Reached` は `PhaseTwo` と同じ深さ2で `reachable`、`reached = true iff m.phase = 2` は3つの検査器で `holds`。`coverage` は根の `if` と部品の2つの `if` を1回ずつ報告した。[構文の試験](../idealis-syntax/tests/includes.rs) で、手で書き下したモデルとの一致、代入しない変数と取り込みのない操作の `x'` の誤り、`update` の `after(…)` の誤りを確かめた。[`x'` の版](../../fixtures/includes/primed/root.ideal) · [書き写した版](../../fixtures/includes/primed/by-hand.ideal)

## 部品の `transition` を、その操作を取り込む根の手で検査する（#311）

書きたいモデル: 部品 `Counter` が自分の操作の性質 `transition Grows on inc { after(n) = before(n) + 1 }` を持ち、根のモデルが `instance c = Counter steps none` と `behavior tick() includes c.inc() { update { ticks = ticks + 1 } }` で環境の記録を足す。現行では `transition c.Grows refers to c.inc, which tick includes; an included behavior is not a step` の型エラーになり、部品の性質は部品だけの根のモデルでしか検査できなかった。

この誤りは #247 の「取り込まれた操作は単独の手ではない」から決めた規則で、`transition … on` が判定する手がなくなるためだった。取り込む手には取り込まれた操作の更新がそのまま含まれるので、その手で判定すれば性質の意味は保たれる。

判断: `transition P on a` の `a` が取り込まれた操作なら、`a` を直接または別の操作を通して取り込む最終的な手のすべてで判定する。選択肢に分かれた操作は、`a` を取り込む選択肢の手だけが対象になる（`on read` は `t_read` だけ）。

- 性質の本体は操作の引数を同じ名前で読む。取り込む手がその引数を自分の同じ名前の引数としてそのまま渡すときだけ受け付け、それ以外は `transition Grows reads h, a parameter of read, which traceRead does not pass as its own parameter h` の型エラーにした。実引数の式に置き換えると、式が状態を読む場合に `after(…)` の中で後の状態を読んでしまい、取り込みの実引数が前の状態を読む規則と食い違うため。性質が引数を読まなければ、実引数は何でもよい。入れ子の取り込みでは各段の実引数を合成して判定する。
- 引数の名前がほかの名前を隠すことは言語全体で禁じている（`shadows another name`）ので、性質が読む状態の名前を取り込む手の引数が隠すことはない。
- どの手からも取り込まれない操作（`steps none` で取り込まれないもの）への `transition … on` は、従来どおり `which is not a step; it runs only through includes` の誤り。判定する手がなく、性質が検査されないまま `holds` になるため。
- `fairness` は対象外で、取り込まれた操作の名前は従来どおり誤り。取り込む手の公平性は取り込まれた操作の公平性と意味が違うため。

検査済みモデルには `transition` の対象の手の名前だけが残り、検査器と IR は変更なしで答える。

確認した結果: 変更前は [回帰試験](../idealis-check/tests/component_transitions.rs) が Issue と同じ型エラーで失敗した。変更後は、部品の中の `on c.add` の性質と、同じ性質を根で `on tick` に書いた版が、参照評価器・explicit・rprob の判定・網羅・深さと SAT の `unsupported` の理由（整数）で一致した。成立する `Adds` は3つの検査器で `holds`（complete）、`+ k + k` の `Doubles` は深さ1で `violated`。[構文の試験](../idealis-syntax/tests/includes.rs) で、入れ子と選択肢での対象の手、引数を別名で渡す手とメンバーを渡す手の誤り、引数を読まない性質での受け付けを確かめた。[部品の版](../../fixtures/includes/transition/component.ideal) · [手で書いた版](../../fixtures/includes/transition/by-hand.ideal)

## 順序の比較の連鎖（#323）

書きたいモデル: TLA+ の `x \in 0..N` を範囲で書く代わりに、`guard { 0 <= n < 3 }` や `data Level = Int where { 0 <= value <= 2 }` と書く。現行構文では、条件の比較は1つの条件に1回だけで `expected a name, got "<"`、`where` は `expected ,, got "<="` になり、`0 <= n and n < 3`・`0 <= value, value <= 2` と書く必要があった（#323 の「1つの条件に比較は1回」）。

判断: `<`・`<=` だけ、または `>`・`>=` だけの連鎖を、隣り合う2項ずつの比較の `and` に読み替える。`a < b <= c` は `(a < b and b <= c)`、`where` の `0 <= value <= 2` は `0 <= value, value <= 2` の2つの節になる。条件では1つの条件の中の論理積（`Formula::And`）になり、手で `0 <= n and n < 3` と書いたものと同じ検査済みモデルと IR になる。間の項は両側の比較に複製し、構文の節点の数もその分だけ数える。向きの混ざった連鎖（`0 < n > m`）は、向きと `and` での書き方を示す構文エラーにした。順序の比較の後の `=`・`!=`・`in`・`not in`（`n < m = 1`）は、比較の結果の Bool を比べる括弧（`(n < m) = f`）か `and` を求める構文エラーにし、`where` の `=`・`!=` を含む連鎖（`0 <= value = 1`）はカンマでの区切りを求める構文エラーにした。`a < b > c` は意味が定まらず、`=` の連鎖は前の項目の Bool 値の比較と区別がつかないため。変更前はどの連鎖も構文エラーだったので、受け付けていたモデルの意味は変わらない。

確認した結果: [構文の試験](../idealis-syntax/tests/chains.rs) で、上りと下りの連鎖、3つ以上の比較、算術を含む項、`where` の連鎖が書き下したモデルと同じ検査済みモデルになり、向きの混ざった連鎖が「one direction」を述べる構文エラーになり、`=`・`!=`・`in` を含む連鎖が向きに触れずに括弧かカンマを求める構文エラーになる。変更前は `expected a name, got "<"`・`expected ,, got "<="` で拒否していた。[検査器の比較](../idealis-check/tests/chains.rs) で、`fixtures/regular-syntax/chains.ideal` が書き下した版と `--checker all` の答え・対応外の理由・IR と生成物で一致した。

## Bool 値の比較を `and`・`or`・`implies` の隣に括弧なしで書かない（#323）

困っていた点: 前の項目で `update` の `flag = a or b` は `a or b` の代入になった。条件の中の同じ字面は、`and`・`or` が `=` より弱い既存の規則で `(flag = a) or b` と読まれ、検査は黙って別の意味で進む。注記だけでは書き手が気づけない（#308 の enum の注意と同じ判断）。

判断: 条件の中で、両辺が Bool 値の `=`・`!=` が括弧なしで `and`・`or`・`implies` の直後か直前にあるとき（`flag = a or b`、`a or b = flag`、`flag != other and n > 0`、`c = a implies b`）、2つの読み方 `(a = b) or c` と `a = (b or c)` を示して括弧を求める型エラーにする。`update` の `c = a implies b` は `c = (a implies b)` の代入で、条件の同じ字面は `(c = a) implies b` と読まれるので、`implies` も `and`・`or` と同じく食い違う。`iff` は対象外にした。Bool 値の `=` は `iff` と同じ演算で結合的なので、`(a = b) iff c` と `a = (b iff c)` は同じ真偽になる。括弧なしの Bool 値そのもの（`flag or other`）も対象外。Bool かどうかは型検査でしか分からないので、構文解析はこの位置の比較を構文解析だけが作る `Formula::BesideConnective` として渡し、型検査が元の比較に戻して型を調べる。型検査より前に走る名前と大きさの走査はこの形を比較と同じく辿り、型検査より後の段（数値の検査・変換・生成）は `unreachable!` にした。型検査の前にこの形を扱わない段があればコンパイル時に分かる。Bool でない値の比較（`stage = Run or stage = Done`）はそのまま受け付け、検査済みモデルも変わらない。

比較した案: 条件の中でも `flag = a or b` を `flag = (a or b)` と読む案は採らなかった。`init { flag = false or n > 0 }` のように既存の読みに頼るモデルの意味が黙って変わる。型を見ずに構文だけで誤りにする案も採らなかった。`stage = Run or stage = Done` のような普通の比較まで拒否することになる。

確認した結果: [構文の試験](../idealis-syntax/tests/bool_values.rs) で、性質・`reachable`・ガード・`bool { … }` の中・量化子の本体・`implies` の前後の該当する比較が型エラーになり、括弧を付けた形・Bool でない比較・`iff` の隣の比較・`and`・`or`・`implies` の隣でない比較は受け付ける。変更前はどれも受け付けていた。コーパス（examples・fixtures・spec・evals/experiments・crates の `.ideal`・`.model` 433本）を検査すると、該当したのは `fixtures/configs/composition/counter.ideal` の `strict = false and served = cap`（`fixtures/configs/composition/system.ideal` と `fixtures/models/composed.ideal` が読み込む）と、この変更の fixture `fixtures/regular-syntax/door.ideal`・`door-block.ideal` の `reachable Alarmed` だった。`implies` を加えた後に `git ls-files` の `.ideal`・`.model` 1350本を検査し直すと、`examples/model-patterns/subscriptions/notice-history.ideal` のガード `policy = Strict implies visible = sent` が加わった。どれも今の意味を保つ括弧（`(strict = false) and served = cap`、`policy = Strict implies (visible = sent)`）で書き直した。括弧は検査済みモデルに節点を加えないので IR は変わらず、0284 の基準との比較でも判定は同じだった。既存の試験では `derive_params.rs` の書き下した式 `(if …) = true or #marked < 2` が該当し、`((if …) = true) or …` に直した。

## `update` の文の `else if`（#313）

書きたいモデル: 状態機械の1歩で条件を順に試す。#313 の例は `if { n = 0 } then { n = 1 } else if { n = 1 } then { n = 2 } else { n = 0 }`。値の `if` は `else if` を受け付けるが、`update` の文の `if` は受け付けず、`Syntax: expected =, got "if"` になった。入れ子（`else { if … }`）で書けるが、あるモデルでは8段になり、段ごとに字下げと閉じ括弧が増えた。

判断: 文の `if` の後の `else if {` を、構文解析の段階で `else { if … }` に置き換える。入れ子の `if` を else の腕として読み、腕の位置（`ancestors`）と分岐の記録（`UpdateBranch`）も入れ子で書いたときと同じものを作る。検査済みモデルは入れ子で書いたモデルと同じなので、参照評価器・explicit（TLA+）・rprob・SAT（Alloy）の変換、コード生成、`explain`・`branches`・`coverage`、IR に変更は要らず、IR も変わらない。続く腕には `then expect unreachable "…"` と `else expect unreachable "…"` をそのまま書ける。`else expect unreachable "…" if { … }` は受け付けない（期待は腕の `{` の前に置く規則のまま）。

比較した案: IR に `else if` の連鎖（条件と腕の列）を加える案は採らなかった。各検査器の変換と生成器に同じ展開を加えることになり、展開した結果は入れ子と区別できない。分岐の記録は入れ子と同じ位置と腕を持つので、`branches` の答えも変わらない（違うのはソースの位置だけ）。

確認した結果: [構文の試験](../idealis-syntax/tests/else_if.rs) で、#313 の例、最後の `else` のない連鎖、`let` とカンマを含む連鎖、腕の `expect unreachable` が、入れ子で書いたモデルと同じ検査済みモデルになり、`then` のない `else if` は `then` を求める構文エラーになる。変更前はどれも `expected =, got "if"` で拒否していた。[検査器の比較](../idealis-check/tests/else_if.rs) で、`fixtures/regular-syntax` の `else-if.ideal`（#313 の例）と `light.ideal`（整数を使わず SAT も答える3段の連鎖）が、入れ子の版と `--checker all` の答え・対応外の理由・生成物（`ir`・`rust`・`typescript`・`go`・`moonbit`・`schema`）で一致し、`branches` と `coverage`（期待した到達不能の腕を含む）と、最後の腕が `scope Int` を出る版の `explain` が、ソースの位置を除いて一致した。例の `crash-recovery/decoder-recovery.ideal`・`recovery-receipt.ideal` を `else if` で書き直し、IR と `coverage` の答えが変わらないことを確かめた。

## `update` の文をカンマで区切る（#323）

困っていた点: `guard` と `init` は条件をカンマで区切れるのに、`update` の代入はカンマを受け付けず、`update { n = n + 1, m = 0 }` が `Syntax: expected a name, got ","` になった。1行に複数の代入を書くと `update { offline = true sent = none }` のように区切りが見えなかった。

判断: `update` の `let`・代入・`if` ブロックの後に、カンマを1つ置ける。改行と混ぜてよく、末尾のカンマも受け付ける。`guard` の `let` の後も同じで、`guard { let next = n + 1, next < 3 }` と書ける。区切りは従来どおり省けるので、既存のモデルは変わらない。カンマを2つ続けることと、文の前のカンマは誤り。`and` を区切りにする案は採らなかった。前の項目で `and` は値の条件の論理積になったので、`flag = a and y = b` が区切りとも論理積とも読める。`with { … }` の公平性の項目は対象外のまま。

確認した結果: [構文の試験](../idealis-syntax/tests/update_commas.rs) で、カンマ・改行・混在・末尾のカンマ、`let` と `if` ブロックの後のカンマが改行で書いたモデルと同じ検査済みモデルになる。変更前は `expected a name, got ","` で拒否していた。[検査器の比較](../idealis-check/tests/update_commas.rs) で、`fixtures/regular-syntax/update-commas.ideal` が1行に1文の版と `--checker all` の答え・対応外の理由・生成物で一致した。例の `outbox/delivery.ideal`・`wasm-memory/view-after-grow.ideal`・`worker-transfer/acknowledgment.ideal` の1行の更新にカンマを入れ、IR の sha256 が変わらないことを確かめた。

## 条件を Bool 値として書く（#323）

書きたいモデル: TLA+ の `Terminated == cur \in {"done", "stopped"}` と `flag' = (flag \/ x > y)` をそのまま写す。現行構文では `derive terminated = stage in Finished + Stopped` が `Syntax: unexpected "in"`、`flag = flag or n + 1 > 1` が `Syntax: expected a name, got "or"` になり、`bool { … }` で囲む必要があった。`not` は条件にだけ書けたので、反転は `open = if { open } then false else true` と書いていた。

判断: Bool 値を書く位置（`update` の右辺と `let`、`guard` の `let`、`derive` の本体、値の `if` の腕、レコードのフィールド、集合の要素、variant・`derive`・`includes` の実引数、括弧の中）では、式を読んだ直後に比較か論理演算子（`and`・`or`・`implies`・`iff`・`in`・`not in`・`=`・`!=`・`<`・`<=`・`>`・`>=`）が続くとき、または `not`・`no`・`some`・`one`・`lone`・束縛つきの `all`・`is(` で始まるとき、条件として読み直して `bool { 条件 }` と同じ `if { 条件 } then true else false` にする。構文解析の段階で同じ式になるので、型検査・各検査器への変換・生成・IR は `bool { … }` と同じものを受け取る。読み直しは、従来なら次の字句で構文エラーになった入力で起きる（`action` のプライム付きの代入は条件と並ぶので対象外にした）。例外は値の `if` の `else` の腕で、条件の中の `if { a } then b else c or a` は従来 `(if … else c) or a` と読まれていた。腕を条件として読み直すと `if … else (c or a)` に変わるので、下の曖昧さの規則でこの字面を構文エラーにした。

条件の文脈（`init`・`guard`・性質・構成の固定）では、`and`・`or`・`implies` が `=` より弱く結合する既存の規則を保つ。`=`・`!=` の右辺に比較が続くとき（`flag = n < 1`）と、右辺が `not` などで始まるときだけ、右辺を条件1つとして読む。`init { flag = a or b }` は従来どおり `(flag = a) or b` と読んでいたが、同じ字面が `update` と意味を変えるので、後の項目（Bool 値の比較を `and`・`or` の隣に括弧なしで書かない）で型エラーにした。

曖昧さの規則: 値の位置の条件では括弧の外の `=` を誤りにした。`x = a = b` は比較とも連鎖した代入とも読め、`flag = a and y = b` は `and` を区切りと誤解した `flag = a` と `y = b` の2つの代入にも見える。どちらも括弧（`flag = (stage = Run)`）か `bool { … }` を求める。条件の文脈の `flag = stage = Run` も同じ誤り。`!=`・`<`・`in` は代入と見誤らないので括弧なしで書ける。量化子の本体の `=` も括弧の外なら誤りにした（本体が値の終わりまで続くので、区切りの誤解が同じく起きる）。値の `if` の `else` の腕は値1つか条件1つで、直後に `and`・`or`・`implies`・`iff`・`=`・`!=`・順序の比較・`in`・`not in` が続くと、2つの読み方 `(if … else a) or b` と `if … else (a or b)` を示して括弧を求める構文エラーにした。条件の中では前者、`update` の値では後者の読みになり、どちらに決めてももう一方の文脈の意味が変わる。条件の中で前者の読みに頼るモデルは、コーパスの `.ideal`・`.model` 1350本にはなかった（どれも括弧で囲んでいた）。`then` の腕は `else` で終わるので曖昧さはない。

読み直しの費用: 値の位置の括弧と条件の括弧はどちらも先に一方で読み、合わなければ戻って読み直す。`((flag) = true) = true` のように入れ子にすると読み直しが段ごとに重なり、18段で6秒かかった（release ビルド）。条件と値の読み取りの結果を宣言の中で開始位置ごとに覚え、2度目は覚えた結果と終わりの位置を使うようにした。読み直しで節点・入れ子の深さ・`bool` の使用を数え直すので、宣言ごとの節点と深さの上限は実際の木を数えたままになる。失敗した読み取りは覚えない（失敗の原因がその上限のこともあるため）。この入れ子は既存の深さの上限（64）まで線形の時間で読め、20段でも1ミリ秒前後だった。読み直しの回数に上限を設ける案は採らなかった。入れ子の段数という、モデルの書き方に関係のない制限が言語に加わるため。

比較した案:

- 型に従って Bool を期待する位置だけで条件を読む案は採らなかった。構文解析は型を知らず、`derive` の本体のように型が後から決まる位置もある。条件を値にした結果は Bool なので、Bool でない位置に書けば型検査が `Bool` と期待した型の不一致として拒否する。
- 条件の文脈でも `flag = a or b` を `flag = (a or b)` と読む案は採らなかった。`guard { mode = Normal or open }` のような既存のモデルの意味が変わる。
- `x = a = b` を `x = (a = b)` と読む案は採らなかった。上の区切りの誤解を防げず、TLA+ も `=` を連鎖させない。

確認した結果: [構文の試験](../idealis-syntax/tests/bool_values.rs) で、更新・`let`・`derive`・値の `if` の腕・フィールド・実引数・条件の右辺に書いた条件が `bool { … }` と同じ検査済みモデルになり、括弧の外の `=` が括弧と `bool {` を案内する構文エラーになる。変更前はそれぞれ `expected a name, got "or"`・`unexpected "in"`・`expected else, got "or"` で拒否していた。[検査器の比較](../idealis-check/tests/bool_values.rs) で、`fixtures/regular-syntax` の `bool-values.ideal`（#323 の再現モデル）と `door.ideal`（整数を使わず SAT も答える）が、`bool { … }` で書いた版と `--checker all` の判定・網羅度・深さ・対応外の理由、`generate` の `ir`・`rust`・`typescript`・`go`・`moonbit`・`schema`（埋め込んだソースを除く）で一致した。`not open` を `if { open } then false else true` と比べると SAT の反例の深さが1と2に分かれた。式が違うので Alloy への変換も違い、SAT の反例は最短とは限らないため。比較の相手は同じ式になる `bool { not open }` にした。

## 操作の引数の範囲を集合の式で書く `behavior step(d: -k..k)`（#321）

書きたいモデル: TLA+ の `Step == \E d \in -K..K : u' = Clamp(u + d, 0, Hi)` と `Create == status' \in {"a", "b"}`、Quint の `oneOf(S)` は、操作の中で集合から値を1つ選ぶ。現行構文では `behavior step(d: -k..k)` が `expected a name, got "-"` になる。回避策は型全体の引数 `d: Int` とガード `d in -k..k` で、`dead-code --instances` が範囲の外の整数を到達しない引数として並べる。

issue で決まっていること: `behavior step(d: -k..k)` と `behavior create(s: Open + Closed)` を書ける。意味はガードで書いた回避策と同じで、引数の組を並べるときだけ集合の要素に絞る。集合の値が `scope Int` に収まらなければ、現在と同じく答えは unknown になる。

決めたこと:

- 引数の型は集合の式の要素の型にする（`-k..k` は `Int`、`0..k` は `Nat`、`Open + Closed` は `Status`、`queue` は `Job`）。式は手の前の状態で評価する。型の位置に名前だけを書いた場合は、量化の束縛（#242）と同じく、sort ならこれまでどおり型全体、関係・前の引数・`enum` のメンバーなら集合の式として読む。`none` や `{}` のように要素の型が決まらない式と二項関係は型エラー。整数の集合には `scope Int` が要る。
- 検査済みモデルでは、引数の型を要素の型にし、ガードの最後の条件に `d in -k..k` を加え、`Action::domains` に集合の式を残す。ガードを持つので、範囲を使わない検査器・生成器・`includes` の展開は型全体の引数とガードとして読み、到達できる状態を広げない。範囲を使う読み手（参照評価器の引数の列挙、`dead-code --instances`、`steps` を通る `pbt-cases`・`explain`・conformance、explicit の TLA+）は集合の要素だけを並べる。ガードを先頭に置く案は、`guard_parts` が引数を読まない条件を先に評価する前提と、条件の位置で記録する `guard_offsets` を崩すので採らなかった。
- 集合の式は状態と、その引数より前の引数を読める（`hop(from: at, to: from.link)`）。後の引数は `the domain of to reads from, a later parameter of hop`、自分自身は `reads d itself` の型エラー。TLA+ の `\E a \in A : \E b \in f(a) : …` と同じ入れ子になり、引数の組を並べる順序が宣言の順に決まる。後の引数を読めるようにすると、並べる順序を式の依存から決め直す必要がある。
- 空集合なら引数の組がなく、その状態では操作を実行できない。ガードで書いた回避策でもガードが偽になるだけなので、判定は同じになる。
- `scope Int` の外の整数を含みうる集合は、参照評価器・explicit・rprob が `step: the domain of d may hold integers outside the scope Int` で対応外と答える。型全体とガードで書くと、範囲の外の値は引数の候補に入らず、`\E d \in -K..K` より狭いモデルを黙って検査するため。集合の要素の範囲は、`fact` と構成が固定する `rel` の値を代入してから算術の範囲検査（`integer_element_bounds`）で見積もる。`-k..k` は `k = 1` と固定すれば `-1..1` になる。状態に保存した整数の集合は `scope Int` の中にあるので受け付ける。状態から計算した端（`u - 1..u + 1`）は範囲の外に出うるので、実際には出ない場合も対応外と答える。#267 で rprob が束縛の範囲に採った見積もりと同じで、検査器のあいだで対応する範囲をそろえるため。SAT は整数のモデルをもともと扱わない。
- `eventually` と `leads_to` の引数には集合の式を書けない（`expected )`）。公平性と前件の意味を引数の範囲と合わせて決める必要があり、issue の対象ではないため。
- 同じ条件のガードを手で書いた場合は、加えずに1つにする。IR から読んだモデルと構成ごとの再検査も同じ規則で、検査を繰り返してもガードは増えない。
- IR: 引数に任意のフィールド `domain`（式）を加え、ガードには `d in domain` を残す。`domain` を知らない読み手でも、型全体とガードとして読めば到達できる状態は同じになる。旧版の読み手は未知のフィールドを拒否するので、`domain` を持つ IR を読めず、黙って誤読することもない。`domain` のない旧 IR はこれまでどおり型全体の引数として読む。`domain` があってガードにない IR は、読むときにガードを加える。
- 生成するバインディング（Rust・TypeScript・Go・MoonBit）は型を変えず、操作のコメントに `d ranges over -k..k, read in the state before the step.` を加える。値の範囲は状態と構成で変わり、型では表せないため。

比較した案:

- 構文解析でガードに書き換え、範囲を残さない案（`includes`・`derive` と同じ扱い）は採らなかった。issue の目的である引数の列挙の絞り込みと、生成物への反映ができない。
- 範囲だけを残し、ガードを加えない案は採らなかった。範囲を読まない読み手（rprob、SAT、`includes` の展開、旧 IR の読み手）が型全体を回り、到達できる状態を広げる。
- 範囲の外の整数を参照評価器と explicit が束縛する案（#267 の束縛と同じ）は採らなかった。ガードで書いた回避策より多くの状態に到達し、外の整数を持てない rprob と答えが分かれる。

各検査器の扱い: 参照評価器は状態ごとに集合を評価し、前の引数を束縛してから次の引数の集合を評価する。集合の要素のうち引数の型に含まれるものだけを束縛するので、ガードで書いた回避策を超えない。explicit は `\E p_d \in (集合) : a_step(p_d)` に写し、デッドロックと公平性の選択肢も同じ範囲で量化する。`a(*)` の公平性は、時相論理式の中で状態の式を評価できないので型全体のままにする。範囲の外の組はガードで実行できない。rprob と SAT は型全体の引数とガードとして答える。

確認した結果: 変更前に、追加した試験はすべて失敗した。構文の試験7件は `Action` に `domains` がなくコンパイルできず、検査器の試験8件は `expected a name, got "-"` で失敗した。変更後は、整数の範囲と `enum` の和（`nondet-assign`）、状態の集合と前の引数を読む集合（`state-set`）、保存した整数の集合（`state-ints`）、空集合（`empty-set`）の4組で、範囲で書いたモデルとガードで書いたモデルの `--checker all` の判定・網羅・深さと SAT の `unsupported` の理由が一致した。`dead-code --instances` は `step` に -1..1 の3件、`create` に `Open` と `Closed` だけを並べ、ガードで書いたモデルは `scope Int` の6件を並べる。引数を読まない条件が一度も成り立たない `reopen` も、集合の要素を到達しない引数として並べる（この確認は修正と同時に加えた）。`pbt-cases` は範囲の外の `d = 2` を含まない。IR は範囲を除けばガードで書いたモデルと同じで、往復しても検査済みモデルは変わらない。範囲が `scope Int` の外に出る `outside-scope` は参照評価器・explicit・rprob が対応外と答え、`scope Int` を広げると `holds` を返す。[検査器の試験](../idealis-check/tests/set_domain.rs) · [構文の試験](../idealis-syntax/tests/set_domain.rs) · [fixture](../../fixtures/set-domain/nondet-assign.ideal)

残った疑問: 状態から計算した端の範囲は、実際には範囲の外に出ない場合も対応外になる。到達する状態だけで判定するには、範囲の外の値を `scope_exit` として報告する仕組みを explicit と rprob に加える必要がある。

## すべての構成が固定する定数 `const`（#319）

困っていた点: 構成が `rel` の固定を書き忘れると、その `rel` は自由なまま残り、検査器は多重度を満たすすべての値を探す。`reachable` はどれかの値で到達すれば成り立つので、構成が意図しない値で合格する。issue のモデルでは、`limit = 2` のつもりの構成 `forgot` が `limit` を書かず、`ReachesLimit` が `limit = 1` の1手の経路で `reachable` になり、終了コードは0だった。TLC は CONSTANT に値を与えない cfg を拒否する。

決まっていること（利用者の判断）: `const limit: one Nat` は定数の宣言で、すべての構成が固定する。固定しない構成はエラーにする。`rel` の意味は変えず、どの構成も固定しない `rel` は自由なまま残る。構成が自由にする `rel` を `free { limit }` のように明示させる案は採らなかった。

この判断の上で決めたこと:

- 表現: 検査済みモデルの `Relation` に `constant` を加えた。`const` は固定を必須にするだけの `rel` で、検査器・生成・反例は `rel` と同じに扱う。固定した `const` は、同じ値を固定した `rel` と同じ答えを返す。
- 固定と数えるもの: 構成の固定と `fact` の連言の一項で、`limit = 値`・`値 = limit`・`no limit` と、列挙型から始まる二項の `const` のすべてのメンバーの固定（`L1.owner = A1, L2.owner = A2`）。`fact` でも構成と同じ書き方を受け付け、一部のメンバーだけなら同じ `owner pins L1 but not L2; pin every member of Lock` のエラー。値は閉じた式（リテラル、メンバー、sort と演算子、`derive`）か、固定済みの `const` を読む閉じた式（`fact { k = 1, limit = k }`、構成の `{ k = 2, limit = k + 1 }`）。読む `const` の値を依存の順に代入して閉じた式にするので、書く順は問わない。`#members = n` のように個数の中で読む `const` も代入する。両辺が `const` の `a = b` はどちらの固定でもあり、一方が固定済みならもう一方を固定する。構成の `false = enabled` は `fact` と同じく `enabled = false` と読む。`1 = k`・`-1 = k`・`1 + 2 = k`・`#s = k` は数字・`-`・`#` で始まるので整数の比較として構文解析されるが、構成ではこれも `k = …` と同じ固定に戻す。両辺が `rel` を名指す構成の固定（`k = j`）は左辺を固定の対象とし、どちらの辺も `rel` を名指さない比較（`1 = 2`）や等号以外の比較は固定の形のエラーのまま。代入は値を複製するので、`k1 = k0 + k0, k2 = k1 + k1, …` のように一段ごとに倍になる連鎖は、複製の前に節点数を数え、パーサの宣言の上限（4096）を超えれば `the pin of k12 exceeds the parser's size limits once the consts it reads are substituted` のエラーにする。互いを読み合う固定（`limit = k, k = limit`、`limit = limit`、どの固定もほかの `const` を待つメンバーごとの固定 `L1.a = L1.b, L1.b = L1.a, …`）は `the pins of k, limit read each other in a cycle` のエラー。自由な `rel`・`var`・自由な `rel` を読む `derive` を読む値は固定と数えない。`or`・`implies`・`not`・量化の中の等式と、`fact { limit > 1, limit < 3 }` のように値を一つに決める制約も固定と数えない。制約が値を一つに決めるかを調べるには解を数える必要があり、構文で判定できる規則のほうが、利用者が書く前に結果を予想できるため。Apalache の `ConstInit` は `N \in 1..3` のような範囲の制約も受け付けるが、この設計は一つの値に決める固定だけを受け付ける。
- 構成のないモデル: `fact` が固定しない `const` は、その宣言の位置のエラー（`const limit is not pinned; a model without configs pins it with fact { limit = value }`）。
- 構成のあるモデル: モデルの `fact` が固定する `const` は、どの構成でも固定済み。そうでない `const` を固定しない構成は、その構成の位置のエラー（`config forgot: const limit is not pinned; every config pins a const with limit = value`）。`fact` と構成の両方が固定してもエラーにしない（値が違えば初期状態がなく `empty`、`rel` と同じ）。
- TLC との対応と idealis 独自の規則: 固定しない `const` をエラーにするのは TLC と同じ（cfg はすべての CONSTANT に値を与える）。一方、TLC は実行ごとに一つの cfg を読むが、idealis はモデルを読むときにすべての構成を検査するので、`--config intended` を選んでも、別の構成 `forgot` の固定漏れでエラーになる。これは idealis 独自の、TLC より厳しい規則で、従来も構成の誤り（未知の性質、型エラー）は読むときにすべて検査していた。`--model` で選ばないモデル（同じファイルのほかの `model`）は読まないので検査しない。これは意図した範囲で、モデルごとに独立に検査できる。
- 多重度と形: `one` に限らず、`lone`・`set`・`some` と二項の `A -> one B` などすべての形に書ける。TLC の CONSTANT も集合や関数の値を取れる。固定の書き方は `rel` と同じ。
- 合成: 部品の `const cap` は `rel` と同じくインスタンスの名前空間に移り（`east_cap`）、構成のモデルの構成が `east.cap = 1` で固定する。固定しなければエラー文は `east.cap` と書く。部品の `fact` で固定してもよい。インスタンスに実引数を渡す構文はないので、根の値を渡すときは従来どおり `port read` を根の `const` につなぐ。
- IR: 関係に任意フィールド `"const": true` を加えた。IR は構成を持たないので、読み込みで `fact` の固定を求める。`generate ir --config 名前` は固定を `fact` に載せるので、そのまま読み戻せる。`const` のない以前の IR は `rel` として読む。
- `checks` と `unchecked`: 検査する性質の選択とは独立に、すべての構成が `const` を固定する。`checks` が選ばない性質や `unchecked`（#304）の性質だけが読む `const` も固定が要る。固定は検査する性質ではなく構成の値を決めるので、選択に合わせて固定の要否を変えない。`unchecked` の性質だけが読む `const` を固定しない構成もエラーになることを確かめた。
- 生成: `const` は `rel` と同じ設定（Rust・TypeScript・Go・MoonBit の `Config`）に入る。固定した値は `witness` の `trace.config`、`pbt-cases` の設定、TLA+ の `Init`（`r_limit = {2}`）、Alloy の `fact` に出て、同じ値を固定した `rel` と同じ TLA+ と Alloy を出す。
- 名前としての `const`: `action` と同じく、最上位の宣言の先頭でだけ宣言として読み、キーワードにはしない。`var const: one Nat` やフィールド名 `const` は従来どおり書ける。リポジトリの `.ideal` と `.model` には `const` という名前は一つもなかった。列挙・variant の `|` の後の `const` は、次の字句が宣言の先頭ならメンバーとして読む。#304 から、次の行が `unchecked invariant …` のときは `unchecked` を宣言と見なさず、`const` を宣言の先頭と読んで `expected :, got "invariant"` になっていた（`rel`・`var` も同じ）。同じ行の `unchecked <性質>` を印とみなす #304 の規則で、次の字句が印なら宣言の先頭として扱うようにした。`rel`・`var` はメンバーの名前にできないので、後ろの宣言の種類によらず `expected a name, got "rel"` になる。

確認した結果: 変更前の `idealis-check` は `const` を `Syntax: unexpected "const"` で拒否し、issue のモデルの `forgot` は `ReachesLimit` を深さ1の `reachable`、終了コード0で返した。変更後、`rel limit` を `const limit` にした issue のモデルは `config forgot` の行で終了コード2になり、`--config intended` を選んでも同じ。`forgot` を除いたモデルの `intended` は、`const` と `rel` で `--checker all` の JSON（時間を除く）が一致した。整数のない `lone`・`set`・二項の `const`（メンバーごとの固定を含む）は、SAT を含む4つの検査器で `rel` と同じ答えを返した。`fixtures/configs/frequency-cap.ideal` と `fixtures/configs/composition/system.ideal` の `rel` を `const` に書き換えた。PR #327 のレビューで、`fact` のメンバーごとの固定と、固定済みの `const` を読む固定が拒否されることが分かった（変更前は `const owner is not pinned`）。修正後は、メンバーごとの `fact` の固定が同じ値の全体の固定と、`limit = k`・`limit = k + 1` の固定がリテラルの固定と、`--checker all` で同じ答えを返す。同じ PR の2回目のレビューで、個数の中で読む `const`（`#members = n`）、`a = 1, a = b` の `b`、構成の `false = enabled` が固定と数えられず、メンバーごとの循環が `a pins L1, L2 but not ;` の誤った文になり、倍になる連鎖（14段）がエラーにならずに受理されることを、修正前の試験の失敗で確かめてから直した。[回帰試験](../idealis-check/tests/constants.rs) · [構文の試験](../idealis-syntax/tests/constants.rs) · [変換の試験](tests/pinned_constants.rs) · [固定漏れの例](../../fixtures/constants/unpinned.ideal)

## SAT の反例の深さと経路（#300）

構文は変えない。答えの意味の判断なので、#284 の項目の続きとしてここに記録する。

困っていた点: SAT の `violated`・`reachable` には深さも経路もなかった。照合の試験（#286）は SAT の反例の深さを `steps` や他の検査器の深さと比べられず、`checker-verify` と同じ検証で再生もできなかった。Alloy の lowering は各手を「どれかの操作か足踏み」の選言で書くので、インスタンスはどの操作が手を作ったかを持たない。

判断: インスタンスの各手を、参照評価器の手（操作と引数の組）のうち次の状態が一致するものと照合して読み戻す。変数が変わらない手は経路から除く（参照評価器に足踏みはなく、状態にとどまるのに操作は要らない）。性質が初めて破れる（満たされる）状態で経路を切り、その操作の数を `depth` にする。`transition` は性質を破る操作を、`Declarations` は宣言を破る操作を最後の手に選ぶ。読み戻せない手は `trace.undecoded` に手の番号と理由を書き、空の経路を返さない。Alloy の反例は最短とは限らないので、`depth` は SAT 自身の反例の深さとし、照合の試験では「`steps` 以下で、complete の最短の深さ以上」を規則にした。complete の深さとの一致を求める案は、正しい反例でも違反になるので採らなかった。最短の深さを `steps` を減らした再探索で求める案は、SAT の呼び出しが深さの数だけ増えるので採らなかった。

確認した結果: [回帰試験](../idealis-check/tests/sat_trace.rs) で、k = 1..3 の深さ k の不変条件・到達・遷移について SAT の深さが参照評価器の深さ k と一致し、経路が検証で再生できる。名前付きの個体と無名の個体を引数に取る操作、2引数の操作と `Declarations`、合成のモデルでも再生できる。照合の試験では SAT の反例がコーパスで148件、乱数モデル300件で216件あり、すべて再生でき、深さの規則の違反はなかった。合成で部品の名前を書いたとおりに戻す #291 はまだ取り込まれていないので、合成の操作名は他の検査器と同じ平坦化した名前のまま。

レビュー（#302）で見つかった問題: 経路を読み戻すと、`transition` の性質で SAT の反例の深さが `steps + 1` になる場合があった。Alloy の trace は lasso で、`check { always { … } }` は最後の状態から循環の先頭へ戻る手でも遷移の性質を判定する。その手は `steps` 回の遷移に含まれないので、`steps` 以内に違反がないモデルで SAT が `violated`（`bounded`）と答えていた。`cur` が A→B→C→A と巡り C→A を禁じるモデル（違反は深さ3）では、変更前の main で `steps = 2` の SAT の答えが `violated`（`bounded`、`steps: 2`）だった。引数つきの `transition … on` でも、`steps = 1` で同じく `violated` だった。この分岐で深さを付けると、これらの答えは `witness depth lies outside the declared coverage` の `error` になった。

判断: 遷移の性質の各手を pred `t_名前` にして、`always` の代わりに `t and after { t and after { … } }` と `steps` 回だけ入れ子にする。位置0から `steps - 1` の手だけを判定するので、循環へ戻る手は判定しない。不変条件・到達・`Declarations` は状態を判定するので、lasso の状態はすべて `steps` 以内にあり、変えない。`steps` 回で終わる経路は最後の状態の足踏みで lasso に延ばせるので、`steps` 以内の違反は従来どおり見つかる。過去の演算子（`before` を `steps` 回重ねて位置を数える）案は、ralloy が過去の演算子の入れ子の深さだけ周回を展開するので採らなかった。式を `steps` 回書き写す案は、ralloy の1式512トークンの上限に掛かるので pred にした。Alloy 6 の `after` は最後の状態でだけ循環の先頭へ進むので、位置 `steps - 1` までの `after` は lasso の閉じ方に依らない。ralloy の `after` は `crates/ralloy/tests/alloy/temporal.json`（Alloy 6.2.0 の記録）で照合済み。`fixtures/rmodel` の corpus に `transition` はないので、`.als` と `oracle.json` は変わらない。

## `scope steps` は遷移の数（#284）

困っていた点: `scope W = 3, steps = 2` のモデルで、2回目の操作の後に破れる不変条件に、SAT が `holds`（`bounded`、`steps: 2`）を返した。参照評価器・explicit・rprob は同じ違反を深さ2で返す。SAT は `steps` をそのまま Alloy の `N steps` に渡していたが、Alloy 6 の `N steps` は初期状態を含む状態の数なので、SAT が調べていたのは1回の遷移までだった。`bounded` の答えが主張する範囲の内側の違反を見落としていた。

Alloy の意味の確認: ralloy の SAT は `var` の関係を `steps` 個の位置ごとに持つ（`crates/ralloy/src/sat/mod.rs` の `copies`、plan 0090 の「位置0..k-1の状態」）。Alloy 6.2.0 で記録した `crates/ralloy/tests/alloy/temporal.json` の `counter` では、3ビットの整数を0から1ずつ増やすと、`-1` に達する（7回の遷移）`Wraps` が `8 steps` で成立し、8つの値を一巡する lasso を求める `NoLasso` は `7 steps` で成立しない。同じ jar（sha256 `6b8c1cb5…`）で issue のモデル（k = 1..3）の lowering を実行し、`k steps` では反例なし、`k + 1 steps` では反例ありを確かめた。

以前の判断との関係: #246 の判断の基準は、参照評価器・explicit・rprob の深さの上限も「初期状態を含む N 個までの状態」とし、CHEATSHEET も `steps` を状態の数と説明していた。一方で、反例の `depth` は遷移の数で数える。上限と深さの単位が違うため、`steps: k` の `bounded` の答えと深さ k の反例が並んでも食い違いとして報告されなかった（`depth >= steps` を上限の外とみなしていた）。

判断（#284 の期待）: `steps = k` はどの検査器でも初期状態からの k 回の遷移を指す。SAT は Alloy に `k + 1 steps` を渡す。参照評価器と rprob は深さ k の状態まで展開し、explicit は rtlc の深さの上限を k にする。`bounded` の答えとの食い違いの判定、検査器の答えの検証、外部検査器の証拠の検査は、深さが `steps` を超えるときだけ上限の外とする。`--sat-steps N` と既定の4も遷移の数として読む。Alloy と ralloy は32状態までなので、利用者が書ける上限は31にした。報告していた範囲を実際の探索に合わせる案（SAT の `coverage` を `steps - 1` にする）は、利用者が書いた `steps` と答えの `steps` が食い違い、他の検査器との単位の違いも残るので採らなかった。

確認した結果: [遷移の数の回帰試験](../idealis-check/tests/sat_steps.rs) で、k = 1..3 について、深さ k の違反・到達・遷移の性質を SAT が `violated`・`reachable`（`bounded`、`steps: k`）で返し、深さ k + 1 のものには `holds`・`unreachable` を返す。SAT の反例は k + 1 状態の trace で、`done` は遷移ごとに1つずつ増え、参照評価器の深さ k と一致する。参照評価器・explicit・rprob は、深さ k + 1 で整数の範囲を外れるカウンタに `steps = k` で `holds`（`bounded`）、`steps = k + 1` で `unknown` を返す。deadlock の性質は SAT が対応外で、上限の内側では答えないので、深さ k の deadlock は完全な探索の `violated`（深さ k）だけが返す。Alloy の lowering が変わったので `fixtures/rmodel/oracle.json` を `evals/experiments/rmodel/oracle.sh`（Alloy 6.2.0、TLC 1.7.4）で記録し直した。20問の Alloy と TLC の判定は変わらず、`.als` の sha256 だけが変わった。例・仕様・fixture の358モデルの判定（`evals/experiments/ideal-rewrite/verdicts.py`）を変更前の main と比べると、変わったのは1問だけだった。`partition-snapshot.ideal` の `BufferContainsOnlyFutureRows` で、SAT が `holds`（`bounded`、`steps: 13`）から `unknown`（予算切れ）になった。14状態の探索が SAT の作業予算を超えたためで、参照評価器と rprob は `holds`（`complete`）のまま。0164 の基準と比べるとこの1問が不一致になるので、新しい基準を `evals/runs/0284-sat-steps-baseline/` に記録した。全体の記録では `partition-repair.ideal` が変更前の main でも変更後でも600秒の上限を超えたので、このモデルだけを単独で記録し直して合わせた（408秒、判定は 0164 の基準と同じ）。SAT の `bounded` の否定の答えが他の検査器の確定した答えと違うのは `ideal-clarity/rules/chain.ideal` の `Last` だけで、到達の深さ5が `steps = 3` より深いので食い違いではない（変更前も同じ）。

## 整数の範囲の sort `sig Month = 1..maxMonth`（#271）

書きたいモデル: TLA+ の `CONSTANTS MaxMonth`、`Months == 1..MaxMonth`、`pm \in [Months -> 0..MaxMonth]`、`Unpaid(m) == {k \in Months : k < m /\ pub[k] /\ pm[k] = 0}` をそのまま写す。現行構文では `pm: Month -> lone Month` の `Month` を整数にできず、`rel pm: Nat -> lone Nat` は `a relation starts at atoms, not at the values of Nat` になる。回避策は `enum Month = M1 | M2 | M3` と `rel index: Month -> one Nat`、`fact { M1.index = 1, … }` で、比較はすべて `k.index < m.index`、次の月は `select(x: Month | x.index = now.index + 1)` になり、`config` で月の数を変えられない。

issue で決まっていること（利用者の判断、2026-12-14）: `sig Month = 1..maxMonth` の両端は整数リテラル、`derive`、`fact` か `config` が固定する `rel`。sort の atom は整数で、`<`・`<=`・算術・`#`・`max`/`min`・範囲・`sum` に使える。範囲の sort は sig と同じく関係の始点と終点、操作の引数、量化と `select` の束縛に書ける。範囲の外の整数を範囲の sort の位置に保存すると `Declarations` の違反になる。

表現の選択: 各検査器が scoped な `sig`・`enum`・`data` の refinement をどう表すかを読み、変更が最も少ない表現を選んだ。

- 参照評価器は sort ごとに atom の列（`Universe::sorts`）を持ち、関係の定義域・量化・引数をその列から作る。整数は `Atom::Int` で、比較と算術は1要素の集合から整数を読む。範囲の sort の atom を `Atom::Int(lo..=hi)` にすれば、関係・量化・引数・比較・算術は既存のまま動く。範囲の外の値は `data` の refinement と同じ `in_domain` の検査で `Declarations` になる。
- explicit 用の TLA+ は sig を `s_Sig == {"Sig0", …}` と書き、`T_r(V) == V \subseteq D_r` で関係を定義域に照らす。範囲の sort を `s_Month == 1..3` と書けば、整数の比較と算術は TLA+ の整数のまま動き、範囲の外の値は `T_r` の検査で `Declarations` になる。ただし整数の値を終点に持つ関係は、値の範囲を `T_r` ではなく `InScope`（`r \subseteq D_r`）で検査し、`scope Int` の外に出た状態として扱う。始点が範囲の sort でも `D_r` は始点を含むので、範囲の外のキーが `scope Int` の外と誤って答えられた（レビューで見つかった）。そこで始点が範囲の sort の関係は、キーを `T_r` の `\A t \in V : t[1] \in s_Month` で検査し、`InScope` は値（`{t[2] : t \in r}`）だけを検査する。
- rprob は `scope Int` の整数を atom のビットとして持ち、`Nat` はその部分集合のビットである。範囲の sort も `scope Int` のビットの部分集合にし、`data` の refinement と同じく許すビットの集合（`refined`）を登録した。`scope Int` の中で範囲の外の整数は refinement の検査で `Declarations` になる。`scope Int` の外の整数にはビットがないので、範囲の sort を保存する関係では書き込みが `scope Int` を出たら `Declarations` として扱う（範囲は `scope Int` の中にあるので、範囲の外でもある）。始点が範囲の sort の関係も同じく扱い、密なビット配置では `scope Int` のすべての整数を行として許し、範囲の外のキーを refinement の検査に回す。疎な配置ではすべての整数の対にビットを割り当てると 64 対を超えるので、割り当てずに、ビットのある対はすべて `scope Int` の中とみなす（ビットのない対の書き込みは `Declarations`）。
- SAT（Alloy）は範囲の sort に `scope Int` を要するので、従来の `integer values: Alloy integers wrap at their bit width` で対応外と答える。

比較した案:

- 構成ごとに `enum` と `index` の符号化へ書き換える案は採らなかった。比較と算術の位置ごとに `.index` と `select` を型に従って挿入する変換が要り、反例の状態が `M1` のような atom で出て、書いたモデルの整数と食い違う。
- `Int` に置き換えて範囲の比較をガードと不変条件に加える案は採らなかった。関係の始点が値になり、参照評価器・TLA+・rprob の関係の表現を値の始点に広げる必要がある。範囲の sort を atom の sort として扱えば、始点は従来どおり sort の atom で、その atom が整数であるだけになる。
- `Model` に `ranges: Vec<RangeSort>`（名前と両端の式）を加え、`sigs` には入れなかった。`sigs` の各要素は `scope` の個体数を持つ前提で、生成するバインディングや TLA+ の atom 名がその前提で書かれているため。型検査では sort の集合に加え、`is_value` は偽にした。値の sort ではないので、関係の始点にも量化の束縛にも書ける。
- 型: 範囲の sort は `Int` の部分 sort（`subsort(Month, Int)`）。範囲の sort と `Nat` や別の範囲の sort は `Int` で合わさる。`Int` や `Nat` の値を範囲の sort の位置に保存すること（`now = now + 1`、`init { now = 1 }`）は型検査で受け付ける。遷移が範囲の外の整数を保存すると検査時に `Declarations` の違反になり、`init { now = 3 }`（`Month = 1..2`）のように初期状態が範囲の外なら初期状態がなく、すべての問いが `empty` になる。`data` の refinement を外れた初期値と同じ扱いである。`Int` を `Nat` に保存する規則と同じく、値の範囲は型ではなく状態で検査する。範囲の sort の集合どうしの `+` は従来の整数の規則どおり算術なので、和集合は `union(pub, m)` と書く。一方、引数のある `derive` の範囲の sort の引数に `Int` の値を渡すこと（`gap(now, now + 1)`）は型エラーのままにした。`derive` は展開されるだけで、渡した整数を範囲に照らす状態がないため、型を外すと範囲の外の整数が検査されずに本体へ流れる。`Nat` の引数に `Int` の値を渡せず、`Nat` の位置への保存は受け付ける既存の規則とも合う。エラーには、任意の整数を渡すなら引数を `Int` と宣言するよう添える。
- 範囲の端の解決: 端は型検査で整数1つの式として検査し（`derive` は展開される）、`var` は読めない。`Model::range_bounds` が、リテラルと算術、`fact` の `rel = 値` を辿って整数を求める。`Model::configured` は構成の固定を `fact` に加えるので、構成ごとに端が決まる（#244 の `fixed_initial_values` と同じく固定を値として読む）。`idealis-syntax` は `idealis-semantics` に依存できないため、整数の固定だけを読む小さな解決を `Model` に置いた。構成を持たないモデル、各構成、IR から読んだモデルのそれぞれで端が決まらなければ型エラーにする。解決できる端は、整数リテラル、`fact` か各 `config` が `rel = 値` で固定する `rel`、それらの `+`・`-`・`*` で、直接書くか `derive` を通して書く。`max`・`min`・`sum`・`#` は解決せず、型エラーのメッセージもこの範囲を述べる。集合を評価する解決を `Model` に持ち込むことになり、TLA+ の `CONSTANTS` を写す端は定数か定数の算術で足りるため。1つの範囲の sort は `scope Int` の上限と同じ 65,536 個まで。
- （フィールドは [#385](#レコードをキーにした関係385) で書けるようにした）範囲の sort を record のフィールド、sequence の要素、variant のペイロードに書くことは型エラーにした。値の定義域の大きさを構成ごとに求め直す必要があり、issue の対象（関係・引数・束縛）に含まれないため。`Int` か `Nat` に `where` を付けた `data` を使う。
- rprob は範囲が `scope Int` の中にあるときだけ答え、外に出る範囲は `sig Day = 1..5 leaves the scope Int: rprob stores integers as bits of the scope` で対応外と答える。参照評価器と explicit は `lo..hi`（#267）と同じく `scope Int` の外の atom も束縛する。
- 生成するバインディング: JSON Schema は範囲の sort を `minimum`・`maximum` 付きの整数にし、二項関係のキーは整数の10進表記にした。Rust・TypeScript・Go・MoonBit の生成は整数の atom の型を持たないので、`range sort Month: typescript bindings have no type for integer atoms yet` で拒否する。
- JSON IR は任意のフィールド `ranges`（`name`・`low`・`high`）に範囲の sort を運ぶ。範囲の sort がないモデルの IR は変わらない。

確認した結果: 変更前の `idealis-check` は `sig Month = 1..maxMonth` を `Syntax: unexpected "="` で拒否した。変更後、`maxMonth` を `config` で 2 と 3 に固定したモデルと、2 個と 3 個のメンバーの `enum` と `index` で書いたモデルで、`PaidAfterPublish`・`LateDebt`・`NoTwoLate`・`Size`・`AllPaid`・`LatestPublished`・`Declarations` の参照評価器・explicit・rprob の判定・網羅度・深さが一致した（SAT はどちらも整数の理由で対応外）。`NoTwoLate` は `maxMonth = 2` で `holds`、3 で `violated` になり、端の固定で定義域が変わる。ガードのない `now = now + 1` は、両方の符号化で `Declarations` が同じ深さで `violated` になった。rprob で範囲の外の整数を `scope Int` の外に書いたときは、反例の最終状態に更新前の値が残る（ビットで表せないため）。参照評価器の反例は範囲の外の整数を示す。PR #277 のレビューで、`Month -> lone Nat` に範囲の外のキー 0 を保存すると、参照評価器は `violated`、explicit と rprob は `unknown`（`scope_exit`）と食い違った。修正後、キー・値・集合の要素のそれぞれで範囲の外の整数を保存するモデルが、`scope Int = 0..3`（rprob の密な配置）と `0..8`（疎な配置）で、3つの検査器とも `Declarations` を深さ1の `violated` と答える。`idealis-check explain` は範囲の外の値を `where` ではなく `Month = 1..maxMonth` の範囲の外として説明する。[回帰試験](../idealis-check/tests/range_sorts.rs)

## 停止を性質として宣言する `deadlock`（#272）

書きたいモデル: トレースのモデルを構成ごとに検査し、トレースを再生しきれずに止まる構成を TLC と同じく停止として報告する。TLC は既定で停止を検査し（`CHECK_DEADLOCK`）、トレース仕様ではトレースを再生できない構成の期待が停止になる。`idealis-check deadlock MODEL --unless 完了条件` は構成のあるモデルを受け付けず（`deadlock does not take --config`）、`reachable` の性質で近似するしかなかった。この近似は、どの手も何かのカウンタを進める場合にしか成り立たない。

構文はユーザーの判断（2026-12-14）で `deadlock 名前 unless { 条件 }` にした。`unless` を省くと、有効な操作がない状態はすべて停止になる。`invariant` と同じく、すべての構成で、答えられるすべての検査器が検査し、構成ごとに `expect holds | violated` を書ける。`violated` には、有効な操作がなく `unless` の条件が偽の状態への経路が付く。既存の CLI の `deadlock` は同じ問いとして残す。

この判断の上で決めたこと:

- 検査済みモデルでは `invariant`・`reachable` と同じ性質の並びに、種類 `deadlock` として置く。式は `unless` の条件で、省いたときは偽。性質の名前の重複検査、`expect` の判定の種類、構成の `expect`、`--question`、`witness` がそのまま使える。性質を別の並びに置く案は、各検査器の「対応しない」の扱いと名前の検査を新しく書く必要があるので採らなかった。
- 操作が有効とは、ある引数でその操作のガードがすべて成り立つこと。更新が範囲を外れる、宣言を破る、同じ状態を返す場合も有効に数える。既存の `deadlock` の既定（`--ignore-stutter` なし）と同じで、TLC が後続状態の有無で数えるのと合う。範囲外や宣言違反の手が残る探索は従来どおり完全ではないので、停止がなければ `unknown` になる。
- 既存の CLI は、`--unless` で指す `reachable` の式を `unless` とする性質を一時的な名前で足し、同じ探索で答える。性質の `violated` は CLI の `reachable`、`holds` は `unreachable`。`--ignore-stutter` は CLI だけの選択肢として残す。CLI も `--config` を受け付ける。
- `scope steps` による深さの上限（#246）では答えない。上限の最後の段の状態は手を調べないので、その段の停止を見落とす。全探索が `unknown` に終わった場合もそのまま `unknown` を返す。
- IR では検査の `kind` に `deadlock` を足し、`formula` に `unless` の条件を載せる。

各検査器の扱い: 参照評価器と rprob は、状態の手をすべて調べた後、有効な手がなければ `unless` を評価する。explicit（rtlc）は `valid => (unless \/ \E 引数 : ガード \/ …)` を不変条件として調べる。TLA+ の変換は `Next` に足踏みの手を含むので、TLC の停止検査では答えられない。SAT は `the SAT lowering does not compile deadlock properties` と対応外を答える。長さ `steps` までのトレースでは、最後の状態で操作が有効かを表せないため。外部の検査器の反例は、最後の状態で有効な操作がなく、その性質の `unless` が偽であることを再生して確かめる。

確認した結果: 2つのハンドラーを読むトレースのモデルに3つの構成（A→B、A→A、B→A）を置いた。参照評価器・explicit・rprob は、A→A で `TraceStuck` を深さ1の `violated`、ほかの2つで `holds` と答えた。`unless` のない `Halts` は、トレースを読み終えた状態も停止なので、すべての構成で `violated`。同じ3つの構成を手で書いた TLA+（`Next` に `ti = 2 /\ UNCHANGED vars` を足したトレース仕様）を TLC 1.8.0 で検査すると、A→A だけが `read("A")` の1手後に `Deadlock reached`、ほかは `No error` だった。`deadlock --config 構成 --unless TraceDone` と `witness 構成 TraceStuck` は同じ経路を返し、rprob の `witness` も一致した。既存の `deadlock` の回帰試験の8つのモデルを性質として書くと、3つの検査器が CLI と同じ判定と深さを返した（範囲外と宣言違反の `unknown`、`empty` を含む）。IR の往復と、構成の IR の判定も一致した。[回帰試験](../idealis-check/tests/deadlock.rs) · [トレースのモデル](../../fixtures/deadlock/trace-replay.ideal)

部品の中の `deadlock`（ユーザーの判断、2026-12-14）: 部品（`export model`）の `invariant` と同じく、名前をインスタンスの名前空間に移す（`fc_Stuck`、構成の `expect` では `fc.Stuck`）。検査するのは合成したモデル全体で、どのインスタンスの操作も有効でなく `unless` が偽の状態を違反にする。部品の操作だけを見る案は、ほかのインスタンスが進める状態を停止と呼ぶことになるので採らなかった。同じ部品の2つのインスタンスでは、片方が終わっても他方が進めるので、`unless` のない `Stuck` は深さ2で `violated` になり、1つのインスタンスでは深さ1。3つの検査器が一致した。合成したモデルの根の `deadlock` も検査できる（部品の状態を読む `unless { east.served = cap }` で3つの検査器が一致した）。`rule` の中にも `invariant` と同じく書ける。

## 整数の範囲 `lo..hi`、単項の `-`、`max` と `min`（#267）

書きたいモデル: TLA+ の `Delta == -DUmax .. DUmax`、`\E d \in Delta : …`、`TypeOK == depth \in 0..Cap`、`MaxVal == IF S = {} THEN 0 ELSE CHOOSE v \in S : \A w \in S : w <= v` をそのまま写す。現行構文では `u in 0..3` が `expected a name, got "."`、`d >= -k` が `expected a signed integer, got -k`、`select(n: Int | …)` が `only atoms are quantified`、`max(s)` が `unknown variant tag max` になった。回避策は範囲を2つの比較に、`-k` を `0 - k` に書き換えることで、最大値は余分な操作引数への量化したガードに書くしかなく、決定的な選択が非決定的な選択に変わる。

issue で決まっていること: `lo..hi` は整数1つの式2つで作る整数の集合（`lo > hi` なら空）で、整数の集合を書く場所と `all`・`some`・`select`・`sum` の束縛に書ける。単項の `-` は任意の整数の式に付く。`max(S)` と `min(S)` は整数の集合から整数1つを返し、空集合には空集合を返す。

issue が決めていなかったことの判断:

- `..` は `scope Int = lo..hi` と同じく2つの `.` の字句で読む。`scope` は整数リテラルだけを取る構成の書式のまま残し、式の `..` は別に読む。式の `.` は join なので、`.` の直後が `.` なら join として読まない。
- `..` は `+`・`-` を含むすべての集合演算子と算術より弱く結合し、並べられない。TLA+ でも `..` は `+` より弱く、`0..N-1` をそのまま写せるため。範囲どうしの和は `(0..1) + (3..4)` と括弧で書く。条件の先頭に書いた範囲（`0..2 = s`）は整数の比較ではなく集合の比較として読む。
- `+` と `-` は、どちらかの辺が字面上の範囲なら和集合と差集合にする。条件が数字・`-`・`#` で始まっても、左辺が範囲か、範囲を辺に持つ `+`・`-` なら、続く `=`・`!=` は集合の比較として読む（`3 - (0..1) = {3}`）。`+` は整数どうしでは算術になるので、範囲は整数1つでないのに算術として型エラーになる。範囲は字面で分かる唯一の手がかりで、`(0..2) + 5` を算術と読む意味はない。範囲以外の整数の集合の和は従来どおり `union(s, 4)`。
- 範囲の型は、`lo` が `Nat` 型なら `Set[Nat]`、それ以外は `Set[Int]`。`Nat` の値以上の整数はすべて0以上なので、`var s: set Nat` に `0..k` を書いても型を変えずにすむ。
- 検査済みモデルと IR に範囲の式を残す（IR の `range`、フィールドは `low` と `high`）。`select(n: Int | lo <= n and n <= hi)` への書き換えは、範囲が `scope Int` を超えたときに超えた整数を落とし、参照評価器の結果を変えるので採らなかった。1つの範囲の要素は算術の範囲検査で 65,536 個（`scope Int` の上限）までに制限する。参照評価器は範囲の要素を並べるため、`0..1000000000` のような範囲を検査に通すとメモリを使い果たすから。
- 単項の `-e` は構文解析で `0 - e` にする。算術と同じ型検査と範囲の検査に乗り、IR にも新しい式は要らない（IR では `sub`）。`-3` のような符号付きリテラルはリテラルのまま。`-` は前置 `#` と同じく `.` だけをとり、`-a.b` は `-(a.b)`、`-a + b` は `(-a) + b`。
- `max` と `min` は呼び出しとして読み、型検査で `max` や `min` という variant のタグがないときだけ `max(S)` と解決する（`keys`・`closure` と同じ）。そのタグを使う既存のモデルを壊さないため。IR は `max` と `min`（フィールドは `of`）。
- `max(S)` は高々1つの整数（`lone` と同じ扱い）で、型検査器が `S` を空でないと分かる位置でだけ整数1つとして使える。分かるのは、`some S`・`one S`・`some max(S)` のガードや `if` の条件の後と、`if { no S } then … else max(S)` の else 側。どちらかの辺が整数1つかそのように空でないと分かる和集合も空でないとする。集合のリテラル `{a, b}` は和集合に置き換わるので、この規則がないと `min({a, b})` が型エラーになる。issue の `if { no S } then 0 else max(S)` を書けるように、`if` の else 側で条件 `no S` の否定を仮定するようにした。

各検査器の扱い:

- 参照評価器は範囲の整数を並べ、`max` と `min` は集合の要素から選ぶ。量化の束縛の数の見積もりでは、リテラルを両端に持つ範囲はその要素数で数える。
- TLA+（explicit）は範囲を `UNION {{x..y : y \in hi} : x \in lo}`、`max(S)` を `LET s == S IN {m \in s : \A w \in s : w =< m}` に写す。整数1つは整数1つの集合で表しているため。`in`・`not in` の右辺の範囲は作らず、`\A v \in e : lo =< v /\ v =< hi` に写す。範囲を作る形では、評価のたびに範囲の整数をすべて並べるため。`-1..33` の `scope Int` で操作の引数 `d: Int` を `d in -k..k`（`k = 6`）で絞るモデルでは、rtlc の work が 3,709,758 から 2,509,255 に減り、比較で書いた形（2,595,005）を下回った。判定は変わらない。
- rprob は範囲を `scope Int` の整数の選択として展開し、`max(S)` は `{v \in Int : v \in S /\ \A w \in Int : w \in S => w <= v}` の選択として展開する。範囲の端の値域を算術の範囲検査（新しい `integer_bounds`）で求め、`scope Int` の外に出うる範囲は `a range may hold integers outside the integer scope` で対応外と答える。rprob の整数は `scope Int` の中にしかビットを持たず、外の整数を黙って落とすと判定が変わるため。計算した整数の集合の `max`・`min` も同じ理由で `the set of max or min may hold integers outside the integer scope` と答える。
- rprob は `e in lo..hi` と `e not in lo..hi` を両端との比較にする。比較は `scope Int` の外の整数でも成り立つので、範囲の要素を並べずにすむ。`e` が整数1つの計算（リテラル、`#`、算術、`sum`）ならそのまま比べ、状態の集合なら要素ごとに比べる。状態の集合の要素は `scope Int` の中にあるため。計算した整数の集合は従来どおり範囲の選択に回す。`max`・`min` も、要素がどれも整数1つのリテラル（`min({x + 1, k})`、`max({lo, min({x, hi})})`）なら `if` を入れ子にした比較に展開し、手で書いた `if` の形と同じ場合に答える。束縛に書いた範囲は、束縛が `scope Int` の整数だけを回るので、外の整数を落として判定を変えうる（`some d: -k..k | d < -1` は外の `-2` だけで成り立つ）。そのため束縛の範囲は、集合として使う範囲と同じく両端が `scope Int` に収まる場合だけ受け付ける。両端の見積もりは、事実（構成の固定を含む）が固定する `rel` の値を代入してから算術の範囲検査で求める。`k = 2` と固定すれば `all d: 0..k | …` は `scope Int = 0..3` で答えられる。
- SAT（Alloy）は範囲を `integer ranges have no Alloy lowering`、`max`・`min` を `max and min have no Alloy lowering` で対応外と答える。`max({#on, #off}) = #User` のように数の `max` は `scope Int` なしで書けるので、整数スコープの有無より先に調べる。調べる前は、Alloy への変換が到達しないはずの枝に入って異常終了し、`--checker all` がどの検査器の答えも出さなかった。
- rprob は `scope Int` がなければ整数を数としてしか持たない。そこで整数1つどうしの比較の片側が整数1つを並べた `max`・`min` なら、数どうしの比較として答える。それ以外の `max`・`min` は `without scope Int, max and min choose only among single integers` で対応外と答える。

`all i: Nat` と `select(x: Nat | …)` の不一致: `all i: Nat | …` は、重み付きセマフォの例（下の「最初に収まる要求を選んでも空きがそろわない」）で、`scope Int` の範囲に限って数値の量化を許したときに入った。そのとき `select` の束縛領域は従来のままにしたので、`select(x: Nat | …)` だけが値の sort として拒否されていた。束縛に書いた `Int` と `Nat` は `scope Int` の整数を表し、判定は `scope Int` に依存する（`all i: Nat | i < 4` は `scope Int = 0..3` で3つの検査器とも `holds`、`0..4` で `violated`）。無限の `Nat` の意味では、`all` が誤って成立し、`some` を使う性質が誤って破れうる。一方 TLC は無限集合 `Nat` 上の量化を列挙できず、`\A i \in Nat : i < 4` を不変条件にすると `TLC encountered a non-enumerable quantifier bound Nat.` で止まる（TLC 2.19 で実行して確認した）。explicit に渡す TLA+ は `Nat` を `0..hi` に置き換えるので、explicit と TLC は同じ有限のモジュールで一致し、idealis が無限の `Nat` の判定を再現すると主張する場面はない。そこで `Int` と `Nat` を `scope Int` の整数として読む意味を保ち、`select` も `all`・`some` と同じく受け付けるようにした。既存の例と回帰試験がこの意味に依存し、`scope` が `Int` の範囲を決める規則（状態の整数も同じ範囲で検査する）とも合うため。TLA+ の有限の範囲を写すときは、`scope` に依存しない `all i: 0..k | …` を使うよう CHEATSHEET に書いた。

`sum(n: Nat | …)` は引き続き型エラー（`Nat is a sort of values, not a set to use in an expression`）。`all`・`some`・`select` の束縛の `Nat` と違い、`sum` の束縛は集合の式で、`Nat` は無限集合になる。束縛の規則に合わせて `scope Int` の整数と読むと、`sum(n: Nat | 1)` が `scope Int` の大きさになり、スコープを変えるだけで値が変わる。範囲は `sum(n: 0..k | …)` と明示する。

確認した結果: 最初の変更の前に、そのとき加えた9件の試験がすべて失敗することを確認した（`expected a name, got "."`、`expected a signed integer, got -k`、`quantifying over Nat: only atoms are quantified` など）。変更後は、範囲・単項の `-`・`max`・範囲の `select` と `sum` で書いたモデルと、比較・`0 - k`・量化したガード・`select(n: Nat | …)` で書いたモデルで、参照評価器・explicit・rprob の判定・網羅度・深さが一致した。`scope Int` を超える範囲では参照評価器と explicit が超えた整数も束縛し、rprob は束縛と集合としての使い方では対応外と答え、`in`・`not in` の右辺なら比較で書いたモデルと同じ判定を返した。範囲を状態に書くと `scope_exit` になった。IR の往復でも判定は変わらない。その後の修正で加えた試験は、範囲・リテラルの `max`・`min` への rprob の対応、和集合が空でない規則、TLA+ の所属の形、数の `max`・`min` の SAT と rprob、条件の先頭の範囲の和について、それぞれ修正前に失敗した。引数を取る `derive` との組み合わせと、集合として使う範囲を TLA+ で作る試験は、回帰を防ぐためのもので最初から通る。試験は [int_ranges.rs](../idealis-check/tests/int_ranges.rs) の16件と [range_membership.rs](tests/range_membership.rs) の2件。

## 引数を取る `derive`（#266）

書きたいモデル: TLA+ の仕様は `Clamp(x, lo, hi) == Max(lo, Min(x, hi))`、`Sat(n) == IF n < Cap THEN n + 1 ELSE n`、`Unpaid(m) == {k \in Months : k < m /\ pub[k] /\ pm[k] = 0}` のような引数つきの演算子を定義し、複数の操作と不変条件で使う。`.ideal` の `derive` は引数を取れず（`derive clamp(x: Int, …) = …` は `expected =, got "("`）、ガードでは `let` も使えない。そのため本体を使う場所ごとに書き写すことになり、あるモデルでは同じ `select` が7回、入れ子の `if` で書いた clamp が2回現れた。

設計は issue で決まっている。`derive name(p: T, …) = 式` の引数の型は操作の引数と同じ（sort・enum・`Int`・`Nat`）で、集合を渡す `set T` も許す。呼び出し `name(e1, …)` はガード・更新・導出・性質・ほかの引数つき導出で使える式。型検査で実引数を代入し、`let` や `includes` と同じく検査済みモデルと IR に呼び出しを残さない。再帰と、本体が束縛する名前を実引数が自由に読む場合（`rename one`）はエラー。実引数は仮引数の型と多重度で検査する。本体が `bool { … }` の導出は条件として使える。

この設計の上で決めたこと:

- 呼び出しは型検査の前だけにある構文木の節（`Expr::Call`）で表し、型検査で本体に置き換える。集合のリテラルと同じ扱い。実引数を呼び出し側で検査してから仮引数に束縛し、本体を呼び出しの位置でもう一度検査する。算術や比較が値1つを要るかどうかは実引数で決まるので、宣言の時点だけの検査では足りないため。束縛には `let` と引数なしの `derive` の展開の仕組みを使い、本体の束縛変数が呼び出し側の量化変数と同じ名前なら、引数なしの `derive` と同じく `_rmodel_bound_N` に付け替える。
- 宣言の位置でも本体を1回検査する。引数をそれぞれ値1つとして束縛し、モデルの名前だけを見せる。呼び出し側の引数・量化変数・`let` を本体が読めると、呼び出す場所で意味が変わる（動的なスコープ）ので `unknown name` にする。一度も呼ばない導出の誤りも見つかる。
- 本体から呼べるのは先に宣言した導出だけにした。引数なしの導出の「先に宣言する」規則とそろえると、相互再帰も書けなくなる。自分自身の呼び出しは `cannot be recursive`、後の宣言の呼び出しは `declared after it` のエラー。操作と性質は導出をすべて検査した後に検査するので、宣言の位置によらず呼べる。
- 字句を先に走査して `derive 名前(` の名前を集め、その名前の後の `(` を呼び出しとして読む。名前が引数つきの導出でなければ、`Tag(x)` は従来どおり variant の値。導出の名前と variant のタグが重なると既存の `duplicate name` になる。
- `derive f()` は構文エラーにし、`derive f = …` を案内する。`f()` は引数のない variant の値と同じ字面になるため。
- `Nat` の引数には `Nat` の部分型の実引数だけを渡せる。呼び出しは値の範囲を実行時に確かめないので、`n - 1` のような `Int` の式は `Int` の引数で受ける。`Int` と `Nat` の引数には、操作の引数と同じく `scope Int` を要る。
- 整数の比較で仮引数の位置に整数リテラルの実引数が来たら、手で書いた比較と同じく `Int` のリテラルにする。そうしないと検査済みモデルと IR がリテラルを値の式として持ち、手で書き下した版と IR が一致しない。判定は変わらない。`#s` の実引数は値の式のまま残す（判定は同じ）。`#s` を `Int::Count` に移すには、実引数を束縛の仕組みを通さずに本体へ置く必要があり、仮引数と同じ名前を実引数が読む場合に取り違えるため。
- 本体と実引数の `if` は `branches` と `coverage` の更新の分岐として記録しない。引数なしの導出の本体と同じ扱い。実引数は本体の中で位置が変わるので、構文解析で記録した分岐の位置が展開後の式と合わなくなるため。
- `config` の固定と、`witness-step`・`observation-pair` の述語からは呼べない。検査済みモデルには引数つきの導出が残らないので、固定の検査（`cannot be called here`）と後から読む述語（`unknown variant tag`）では本体が見えないため。
- 展開の大きさは、引数なしの導出と同じモデル全体の上限（`expanded derivations exceed the model size limit`）で数える。入れ子の呼び出しが式を指数的に大きくしても検査が止まるようにするため。

各検査器の扱い: 検査済みモデルに呼び出しがないので、参照評価器・explicit・rprob・SAT・IR・生成コードは変更なしで答える。SAT は書き下した式と同じ理由で対応外と答える（整数は `Alloy integers wrap at their bit width`、`select` は `set selection requires Alloy comprehension`）。

確認した結果: 変更前は構文の試験 10 件と検査器の比較 2 件がすべて `expected =, got "("` で失敗した。変更後は clamp・飽和する加算・引数つきの `select` とその上の述語の3つのモデルで、手で書き下したモデルと `--checker all` の判定・網羅・深さ、SAT の `unsupported` の理由が一致し、`generate … ir` の出力も一致した。構成の部品の中で宣言した引数つきの導出も、インスタンスの名前空間で呼べることを手元で確かめた。[検査器の比較](../idealis-check/tests/derive_params.rs) · [構文の試験](../idealis-syntax/tests/derive_params.rs) · [clamp](../../fixtures/derive-params/clamp.ideal) · [飽和する加算](../../fixtures/derive-params/saturate.ideal) · [引数つきの select](../../fixtures/derive-params/select.ideal)

## 集合のリテラル `{a, b}` と集合の式で束縛する量化（#242）

書きたいモデル: TLA+ の `Values = {1, 2}` を `config c { values = {1, 2} }` と書き、`\A r \in reads : r[1] = r[2]` を `all r: reads | r.a = r.b` と書く（`var reads: set Snapshot`、`record Snapshot { a: Nat, b: Nat }`）。現行構文では `{1, 2}` が `expected a name` になり、`union(1, 2)` と書き換える必要があった（`1 + 2` は算術）。量化は sort 名しか束縛できず、`all r: Snapshot | …` は `values have no fixed set`、`all r: reads | …` は `unknown sig reads` だった。回避策はフィールドごとの量化 `all a, b: Nat | Snapshot { a: a, b: b } in reads implies a = b` で、元のモデルと形が変わる。

決めたこと:

- `{e1, e2, …}` は集合のリテラル。要素は1つの値か atom（または対 `a -> b`）で、すべて同じ sort に合わせる。集合を要素に書くと型エラーにする。TLA+ の `{s, t}` は集合の集合だが、idealis には入れ子の集合がないので、和に平らにすると意味が黙って変わるため。型検査で `union` の連鎖に置き換えるので、検査済みモデルと IR には新しい式を足さない。要素の中の条件式（束縛した条件式を含む）が記録する分岐の位置は、置き換えた後の和の木の位置に直す。直さないと要素が1つか3つ以上のリテラルで `coverage` が `branch metadata does not match step` で止まり、束縛した条件式の分岐は報告から消えていた。`config` の固定に書いたリテラルは、既存の `union(1, 2)` と同じく閉じた値として固定になる。
- `{}` を許し、`none` と同じ空集合にする。TLA+ の `{}` をそのまま写せるようにするため。`none` は残す。
- 二つの enum が共有するメンバー名は、期待する型から各要素を解決する（`p = {Waiting, Done}`）。
- 条件の先頭の `{` は従来どおり条件のまとまり。対応する `}` の直後が `= != in not in & + ++ -> . < <= > >=` のどれかのときだけリテラルとして読む。`-` は次の条件の負の数と区別できないので含めない。
- `all`・`some`・`select` の束縛に集合の式を書ける。`sum` と同じく、式は束縛の外で評価して要素ごとに変数を束縛する。変数は自分の範囲の式では見えない（`all s: s.next | …` は `unknown name s`）。範囲に名前だけを書いた場合、sort ならこれまでどおり sort 全体、関係・束縛・量化変数・メンバーなら集合の式として読む。それ以外の未知の名前は従来の `unknown sig` のまま。
- 集合の式なら要素の sort は atom・値（record・variant・sequence）・整数のどれでもよい。値の sort を直接束縛する `all r: Snapshot | …` は型エラーのままにし、`all r: reads | …` のように集合の式で書くよう案内する。値の sort 全体は有限でも大きくなりやすく、元のモデルが束縛しているのも状態の集合だから。
- `none`・`{}` のように sort が決まらない範囲は型エラー（`no known sort`）。束縛する変数の型が決まらないため。
- 検査済みモデルでは量化と `select` に範囲の式（`Option`）を持たせる。`all r: S | r in E implies p` への書き換えは、値の sort 全体を列挙することになり、IR からもとの形が消えるので採らなかった。IR では `all`・`exists`・`select` の任意フィールド `domain` に運ぶ。

各検査器の扱い: 参照評価器は範囲の式の要素だけを束縛する。TLA+（explicit）は `\A v \in 式 : …`・`{v \in 式 : …}` に写す。値や整数の集合の `sum` は sort の atom を並べて展開できないので、項の値ごとに要素数を掛けて足す再帰の補助演算子 `idealis_sum` に写す。explicit は record の `CHOOSE` の順序を持たないため、補助演算子が選ぶのは整数の対だけにした。rprob は sort の要素ごとに範囲への所属を条件に加えて展開する（`all` は含意、`some`・`select` は連言）。整数の範囲がスコープ外の整数を含みうる式なら、その要素は展開に現れず判定が変わるので対応外と答える（`scope Int = 0..2` の `all n: {3} | n < 3` は参照評価器では `violated`）。SAT（Alloy）は atom の範囲を `all v: 式 | …` に写す。値を含むモデルと `select` は従来の理由で対応外と答える。

確認した結果: 書き換え前に 13 件の試験がすべて失敗することを確認した（`expected a name, got "{"`、`unknown sig reads` など）。変更後は、issue の `NoTornRead` を集合の式で書いた版とフィールドごとの回避策の両方で、参照評価器・explicit・rprob がどちらも `violated` を返す。`select` の個数、同じ項の値を持つ要素の `sum`、atom と整数リテラルの範囲、`config` の固定、`fact`、ガード、更新、IR の往復でも3つの検査器の判定が一致した。atom だけのモデルでは SAT も答える。[回帰試験](../idealis-check/tests/set_literals.rs)

## 既存の操作を取り込む `includes`（#247）

書きたいモデル: TLA+ のトレース検証は、`EXTENDS` したモジュールの操作に条件と代入を足す（`TraceRead == Trace[ti] = "Read" /\ Read(h) /\ ti' = ti + 1`）。`.ideal` では新しい操作から既存の操作を呼べず、部品の操作は `instance` を通しても `fc.read()` と書けない（`expected =, got "("`）。基のモデルの変数と操作をトレースのモデルに写すしかなく、両者がずれる。

構文は `behavior traceRead(h: Handler) includes read(h) { guard { … } update { … } }` にした（ユーザーの判断、2026-12-10）。取り込んだ操作のガードと更新を自分のものと連言にし、同じ変数への2回の代入は1つの操作の中と同じく `assigned twice` のエラーにする。

この判断の上で決めたこと:

- 部品の操作は `includes fc.read(h)` と書く。構成の根で `fc.head` を `fc_head` に置き換える既存の規則で `fc_read` になり、結合したモデルでは1つのモデルの `includes` と同じに扱う。`fc_read` という内部名は書かせない。部品の状態を読む書き方（`fc.head`）とそろうため。
- 取り込まれた操作は、単独の操作ではなくなる。TLA+ のトレース仕様では `Next` にトレースの操作だけを並べ、`Read` は単独の手にならない。部品の操作が単独の手に残ると、トレースに関係なく `fc_read` を実行できてしまい、トレースが止まる状態（TLA+ の deadlock）を検出できない。単独の手も残したいときは、本体の空の別名 `behavior again(h: Handler) includes read(h) {}` を足す。`fairness`・`transition … on read` で取り込まれた操作の名前を使うとエラーにする（`transition` は #311 で、取り込む手で判定するよう変えた）。部品で `export` した操作は公開の対象から外す（基の部品を書き換えずにトレースのモデルを作れるように、エラーにはしない）。
- 複数の `includes` を許す（`includes read(h), switch(m)`）。TLA+ の `A /\ B` と同じく連言は順序によらず、代入の重複は `assigned twice` で止まる。ガードと更新は書いた順、自分の分は最後に並べる。取り込んだ操作がさらに `includes` を持ってもよく、循環は `includes itself` のエラー。
- 実引数は、取り込む側の引数の名前か、仮引数の型の `enum` のメンバーに限る。引数は原子1つなので、名前の置き換えで意味が変わらない。任意の式を許すと、`one` でない式を原子として扱う意味を決める必要がある。式で決まる値は、引数を足してガードで `h = 式` と書けば同じ意味になる。引数の型は仮引数の型か、その部分型（和の型の構成要素）でなければならない。この制限は #275 で外し、値1つの式を許した（次の節）。
- 展開は型検査の後に行う。`let` の束縛と、複数の `enum` が共有するメンバーの内部名を解決した後の式に、実引数を代入する。取り込まれた操作が量化などで束縛する名前が、取り込む側の引数の名前と同じ場合はエラーにする（`read binds x, a parameter of t; rename one`）。1つの操作の中で同じ名前を二度束縛すると TLA+ の変換が不正になるため。
- 検査済みモデルには `includes` を残さない。手で書き下した操作と同じモデルになり、参照評価器・explicit・rprob・SAT・IR・生成コードは変更なしで答える。IR は展開後の操作を持ち、往復しても判定は変わらない。
- 構成の所有権の検査では、取り込んだ更新は取り込まれた操作のもの、自分の `update` は自分のものとして扱う。トレースの操作が自分の `update` で部品の状態を書くと、従来どおり `cannot write` になる。
- 取り込んだ操作の値の `if` は、取り込む側の操作の分岐として `idealis-check branches` と `coverage` に出る。位置は取り込まれた操作のソースを指す。

確認した結果: 1つのモデルと部品の操作のそれぞれで、`includes` のモデルと、手で書き下したモデルを `--checker all` で比べ、参照評価器・explicit・rprob の判定・網羅・深さと SAT の `unsupported` の理由（整数）が一致した。トレースを再生できる場合は `TraceDone` が深さ2で `reachable`、`deadlock --unless TraceDone` は `unreachable`。トレースが同じハンドラーを2回読む場合は、取り込んだガード `h not in reads` が2手目を拒み、`TraceDone` は `unreachable`、`deadlock` は1手で止まる状態を返し、どちらも手書きの版と JSON が一致した。1つのモデルでは `generate … ir` の出力も一致した。[回帰試験](../idealis-check/tests/includes.rs) · [構文の試験](../idealis-syntax/tests/includes.rs) · [1つのモデル](../../fixtures/includes/trace.ideal) · [部品の操作](../../fixtures/includes/composition/trace.ideal)

## 部品の操作のうち単独の手を選ぶ `instance … steps`（#270）

書きたいモデル: 部品を拡張する TLA+ のトレース仕様では、`Next` にトレースの操作だけを並べる（`TraceSpec == TraceInit /\ [][TraceStep \/ TraceDone]_vars`）。部品の操作は、トレースの操作から呼ばれたときだけ手になる。`.ideal` の `instance fc = Component` は部品の操作をすべて根のモデルの手にし、`includes fc.read(h)` が外すのは取り込んだ操作だけだった。取り込まない `fc.atomicStep` は単独で実行でき、初期状態から1手の `reachable` が参照評価器・explicit・rprob で深さ1の `reachable` になり、TLC なら初期状態で報告する deadlock が見つからなかった。回避策はガードが偽の操作で取り込むことだけだった。

構文は `instance fc = Component steps none` と `instance fc = Component steps read, decide` にした（ユーザーの判断、2026-12-14）。`steps` がなければ従来どおりすべての操作が手になる。`steps none` ならどれも単独の手にならず、`includes` を通してだけ実行される。名前を並べれば、その操作だけが単独の手に残る。

この判断の上で決めたこと:

- 単独の手でない操作は、取り込まれた操作と同じ仕組みで外す。構成を結合したモデルでは、インスタンスの断片の先頭に `not step fc_atomicStep, fc_read` を置き、構文の層の `includes` の展開が、取り込まれた操作と合わせて操作の一覧から外す。`fairness`・`transition … on`・`branches` でのエラー、公開の対象からの除外、IR に操作が残らないことは `includes` と共有する。結合したモデルの文字列に残すのは、生成した Rust の束縛がその文字列を埋め込み、適合検査で読み直すため。構文の層に別の入力で渡すと、読み直したモデルに操作が戻る。
- `not step` は結合したモデルのための書き方で、利用者向けの書き方は `instance … steps` だけとして案内する。1つのモデルに直接書いても同じ意味で読む（TLA+ で `Next` に入れない操作を定義するのと同じ）。
- `steps` の名前の検査は構成の層で行う。部品にない名前は `Log has no behavior nope`、重複は `steps names atomicStep twice`、`none` と名前の併記は `steps none cannot be combined with behavior names`、`steps` の後に名前がなければ `expected steps none or behavior names`。位置は `instance` の行を指す。
- `steps` に並べた操作を根で `includes` すると、その操作は取り込まれた操作として手から外れる。`includes` の規則を優先し、エラーにはしない。単独の手にも残すには、`includes` の場合と同じく本体の空の別名を足す。
- 単独の手でない操作の名前を `fairness` などで使ったときのエラーは `fairness refers to fc.atomicStep, which is not a step; it runs only through includes`。結合後の名前を示す。

確認した結果: 変更前は `steps` を含む構成がすべて `Syntax: unexpected "steps"` で失敗した。変更後は、`steps none` の構成と、`atomicStep` を持たない手書きのモデルを `--checker all` で比べ、参照評価器・explicit・rprob の判定・網羅・深さと SAT の `unsupported` の理由が一致した。`TraceDone` と `Opened` はどちらも `unreachable`、`deadlock --unless TraceDone` は命令なしの初期状態を返し、手書きの版と JSON が一致した。`steps atomicStep` では `Opened` が深さ1、`TraceDone` が深さ2で `reachable` になり、手書きの版と一致した。`steps` のない構成では、従来どおり `Opened` が深さ1で `reachable`、deadlock は `unreachable` だった。`generate … ir` の出力は、どちらの構成も手書きの版と一致した。[回帰試験](../idealis-check/tests/instance_steps.rs) · [構文の試験](../idealis-syntax/tests/includes.rs) · [構成の例](../../fixtures/includes/steps/trace.ideal)

## `includes` の式の実引数と、1つの操作の中の選択肢（#275）

書きたいモデル: TLA+ のトレース検証は、トレースの位置の事象で取り込む操作を選び（`LET e == Trace[ti] IN (e.action = "Read" /\ Read(e.handler)) \/ (e.action = "Decide" /\ Decide(e.handler))`）、`CASE` でモードごとに操作を分ける（`Write(w) == CASE Mode = "blind" -> WriteBlind(w) [] …`）。`.ideal` では `includes` の実引数が引数の名前か `enum` のメンバーに限られ、`includes fc.read(at(trace, ti).handler)` は構文エラーだった。選択肢も書けず、トレースの1手は `traceRead(h)` と `traceDecide(h)` に分かれ、それぞれが位置のガードと `ti = ti + 1` を繰り返す。`Write(w)` は名前を失い、`fairness` にすべての選択肢を並べる必要があった。

設計はユーザーの判断（2026-12-14）。実引数は仮引数の型の値1つになる任意の式で、手の前の状態で評価する（TLA+ の演算子の実引数の置き換えと同じ）。取り込まれた操作が束縛する名前を実引数が自由に読む場合は `rename one` のエラー（#266 と同じ）。選択肢は条件と1つ以上の `includes` の組で、操作の `guard` と `update` はすべての選択肢に共通。操作は、ガードと、少なくとも1つの選択肢の条件と取り込んだガードが成り立つときに実行できる。検査済みモデルでは選択肢ごとに1つの操作にし、操作の名前は `fairness`（選択肢の和の公平性）・`transition … on`・反例の出力で使える。最終的な構文は実装側で決める。

構文は issue の案のとおり、`guard` と `update` の間に `when { 条件 } includes a(…), b(…)` を `or` でつないで並べる形にした。

```text
behavior traceStep() {
  guard { some at(trace, ti) }
  when { at(trace, ti).kind = Read } includes read(at(trace, ti).handler)
  or when { at(trace, ti).kind = Decide } includes decide(at(trace, ti).handler)
  update { ti = ti + 1 }
}
```

- `or when` にしたのは、TLA+ の `\/` と `.ideal` の論理式の `or` と同じ語で、選択肢が論理和であることが読めるため。`alternatives { … }` のような囲みのブロックは、選択肢が1種類しかない現状では入れ子を1段増やすだけになる。`when` はこの位置でだけ意味を持ち、キーワードには加えない（`guard` と `update` と同じ扱い）。
- 選択肢が1つの操作も許し、`behavior` の名前のまま1つの操作にする。引数の後の `includes` では取り込んだガードが自分の `guard` より前に来るので、実引数が値1つであることを示す条件を先に置くにはこの形が要る（下の実引数の検査を参照）。レビュー前は「ガードと引数の後の `includes` で同じ意味になる」としてエラーにしていたが、実引数の検査の順序を直した結果、同じ意味にならなくなった。
- 本体の `includes` と組み合わせてよい。`behavior t(…) includes a(…) { guard { … } when … }` は、`a` をすべての選択肢に取り込む。

この判断の上で決めたこと:

- 実引数の検査は、取り込む側の操作の型検査の中で、展開後のガードと同じ順に行う。#247 の順序（取り込んだガードが先、自分の分は最後）を保つため、引数の後の `includes` の実引数は自分の `guard` より前に検査し、自分の `guard` は値1つの根拠にならない。選択肢の `includes` の実引数は、共通の `guard` と選択肢の条件の後に検査する。型が合わなければ `t: argument 1 of read is Set[Mode], but h is Set[Handler]`、値が1つと示せなければ `t: argument 1 of read needs one value of Handler` のエラーで、引数の後の `includes` では `when { … } includes read(…)` に `some` を置くよう案内する。`let` の値や #266 の実引数と同じく、先に検査したガードや条件の `some at(trace, ti)` が値1つの根拠になる。レビューで、自分の `guard` の `some owner` を根拠に受け付けた `includes add(owner)` が、展開後は空の `owner` で取り込んだガードを評価し、参照評価器が異常終了、explicit が `error`、rprob だけが答える食い違いが見つかり、この順序に直した。取り込みが入れ子になっても、各段の実引数はその段の展開後の順で検査する。範囲外の `at` は空になり、空の実引数を受けた操作は意味が決まらないため、空でありうる式は受け付けない。以前のエラー文（`argument m of read is a Mode, not a Handler`、`is not a parameter of t or a member of Handler`）はこの形に置き換えた。
- 展開は従来どおり型検査の後で、検査済みの実引数の式を仮引数の名前の位置に代入する。取り込まれた操作の束縛する名前が、取り込む側の引数か実引数の自由な名前と同じ場合はエラー（`… binds x, a parameter of t; rename one`、`… binds x, which argument 1 reads; rename one`）。
- 実引数が仮引数を2回読むと（`includes f(x + x)`）、代入した式は取り込みの段ごとに2倍になり、ソースの大きさでは展開後の大きさを抑えられない。1つの `includes` の代入で作った式の節点の数と深さを、IR の読み込みと同じ上限で検査し、超えれば `t: including f exceeds the declaration size limit` のエラーにする。
- 選択肢の操作のガードは、本体の `includes` のガード、自分の `guard`、選択肢の条件、選択肢の `includes` のガードの順に、更新は本体の `includes`、選択肢の `includes`、自分の `update` の順に並べる。書いた順と同じで、TLA+ の `G /\ (c /\ Read(e.handler)) /\ ti' = ti + 1` とも同じ。同じ変数を2回代入すると選択肢ごとに `assigned twice`。
- 選択肢の操作の名前は、`behavior` の名前と取り込んだ操作の名前を `_` でつないだもの（`traceStep_read`、構成では `traceStep_fc_read`）。同じ操作の並びを取り込む選択肢が複数あれば、書いた順に `_1`、`_2` を付ける。部品の中の選択肢は、構成で操作の名前に部品の名前が付いた後に名前を作るので、単独では `flip_flipX` の操作がインスタンス `fc` の中では `fc_flip_fc_flipX` になる。`fc_flip_flipX` に縮めるには、構文の検査が知らないインスタンスの接頭辞を取り除く必要があり、利用者が `_` を含む名前（`trace_step` が `trace_read` を取り込む）を書いたときと区別できないため、縮めなかった。名前がほかの宣言と重なれば `t: alternative t_read is already declared; rename one`。TLA+ の識別子と JSON IR の名前にそのまま使え、反例の手（`deadlock` の `kind` など）に `behavior` の名前と選択肢が出る。条件に名前を付ける構文は加えなかった。
- `fairness weak t` は `weak (t_a | t_b)` に書き換える。引数ごとの `weak t(*)` は、複数の操作の引数ごとの公平性を表す規則がないのでエラー（`fairness weak t(*): t has alternatives; per-argument fairness of several actions is not supported`）。
- `transition … on t` は、どの選択肢の手でも成り立つことを検査する。検査済みモデルの `TransitionCheck` の `action: Option<String>` を `actions: Vec<String>`（空ならすべての手）に変え、参照評価器・explicit（TLA+ の `a_t_a(p) \/ a_t_b(p)` と Alloy の `or`）・rprob・例の検査を合わせた。選択肢は引数を共有するので、`transition` の式は引数を読める。JSON IR は1つなら従来どおり `action`、複数なら `actions` に持ち、両方を書いた IR、同じ操作を2回挙げた IR（`transition T names a twice`）、引数の名前か sort が違う操作を並べた IR（`transition T: a and b take different parameters`）は読み込みでエラーにする。`transition` の式は引数を読めるので、引数の違う操作を並べると評価できない。
- 選択肢を持つ操作を `includes` するとエラー（`u includes t, which has alternatives; include the behavior of one alternative`）。取り込む側を選択肢の組み合わせに分ける意味は決めていない。
- 部品で `export` した選択肢を持つ操作は、公開の対象として選択肢の操作に置き換える。
- `instance fc = C steps none`（#270）で単独の手から外した部品の操作も、取り込まれた操作と同じく式の実引数と選択肢で取り込める。`steps` で外した操作が選択肢を持つ場合は、選択肢の操作もまとめて手から外れる。
- 操作の名前を受け取るコマンド（`witness-step`・`branches`・`dead-code --instances`）に選択肢を持つ操作の名前を渡すと、`t has alternatives t_a, t_b; name one` のエラーで選択肢の操作の名前を示す。
- 構成のモデルのエラー文では、部品の宣言の内部名 `fc_read` を、ソースの書き方 `fc.read` で示す。根のソースが同じ名前を自分で書いている場合はそのまま。

確認した結果: 型検査と展開の試験 9 件（式の実引数、`some` による値1つ、選択肢、`fairness`、`transition`、同じ操作の番号、エラー）は変更前に失敗した。変更前のバイナリは選択肢のモデルを `expected }, got "when"` で拒んだ。変更後は、issue のトレースの手と `Write(w)` の振り分けを、手で分けたモデルと `--checker all` で比べ、参照評価器・explicit・rprob の判定・網羅・深さと SAT の `unsupported` の理由（整数）が一致した。トレースを再生できる場合は `TraceDone` が深さ3で `reachable`、`deadlock --unless TraceDone` は `unreachable`。B を読む前に B を決める事象に変えると `TraceDone` は `unreachable`、`deadlock` は `traceStep_read`、`traceStep_decide` の2手で止まる状態を返し、手で分けた版と JSON が一致した。`fairness weak write` と `weak (write_writeBlind | write_writeCas | write_writeAdd)` は `eventually Owned` がともに `holds`、公平性を外すとともに `violated`。`transition Advances on traceStep` は3つの検査器で `holds`、片方の選択肢だけで破れる式に変えると深さ2で `violated` になり、手で分けた版の `AdvancesDecide` と判定と深さが一致した。IR は `actions` を持ち、IR から読み直したモデルの判定は元と同じ。部品の中の選択肢（インスタンスの `flip`）と根のトレースの手を、手で分けた1つのモデルと比べ、判定が一致した。`steps none` のインスタンスの `read`・`decide` を選択肢で取り込むトレースも、手で分けたモデルと判定・`deadlock` の出力が一致した。`strong fc.flip` は `strong (fc_flip_fc_flipX | fc_flip_fc_flipY)` と同じく `eventually` が `holds`、公平性を外すとともに `violated`。レビュー後に足した試験（自分の `guard` を根拠にした実引数の拒否、入れ子の取り込み、引数の違う `actions` の IR、コマンドのエラー文、`fc.read` の表記）は、修正前に失敗した。入力の終わりで切れた `includes` の並びと、段ごとに2倍になる実引数の試験も、修正前はそれぞれ添字の範囲外の異常終了と停止で失敗した。[回帰試験](../idealis-check/tests/includes.rs) · [構文の試験](../idealis-syntax/tests/includes.rs) · [トレース](../../fixtures/includes/alternatives/trace.ideal) · [振り分け](../../fixtures/includes/alternatives/dispatch.ideal)

## `guard` の先頭の `let`（#282）

書きたいモデル: TLA+ のトレース検証は、位置の事象に一度だけ名前を付け（`LET e == Trace[ti] IN (e.action = "Read" /\ Read(e.handler)) \/ …`）、条件と取り込む操作の引数でその名前を読む。`.ideal` の `let` は `update` の先頭にしか書けず、#275 の選択肢でも `at(trace, ti - 1)` を共通の `guard`、各 `when` の条件、各実引数で書き直すことになっていた。

構文は issue の案のとおり、`guard` の先頭に `update` と同じ `let 名前 = 式` を置く形にした。

```text
behavior traceStep() {
  guard {
    let e = at(trace, ti - 1)
    some e
  }
  when { e.action = Read } includes fc.read(e.handler)
  or when { e.action = Decide } includes fc.decide(e.handler)
  update { ti = ti + 1 }
}
```

- 束縛は手の前の状態で読む式で、名前はガードの残り、すべての `when` の条件とその `includes` の実引数、`update`（`update` の `let` を含む）から読める。`update` の `let` と同じく型検査で式に置き換え、検査済みモデルと IR に局所変数を持たせない。どの検査器も、手で置き換えたモデルと同じ問題を解く。
- 値1つの根拠は従来の規則のままにした。束縛の式は使う位置に置き換えてから検査するので、`let e = at(trace, ti - 1)` の後の `some e` は `some at(trace, ti - 1)` として後続の条件と実引数の根拠になる。`some e` がなければ `includes read(e.handler)` は `needs one value of Handler` のエラー。値1つの根拠は選択肢をまたがない。1つ目の選択肢の条件の `some e` は2つ目の選択肢の実引数の根拠にならず、2つ目は同じエラーになる。束縛を定義する位置では値1つを要求しない（`let h = e.handler` は `some e` より前に書ける）。値1つが要る演算（整数の比較や算術）は、`update` の `let` と同じく定義の位置で検査する。
- 引数の後の `includes` の実引数は、#275 の順序で自分の `guard` より前に検査する。そこで束縛を読めるようにすると、取り込んだガードが自分の `some e` より先に評価され、#275 のレビューで見つけた空の実引数の問題が戻る。束縛を読む実引数は `t: argument 1 of read reads e, a binding of t's guard; includes after the parameters are checked before the guard, so include read in when { … } includes read(…)` のエラーにした。未知の名前のエラーでは、`when` に移せば書けることが分からないため。
- 状態・引数・先の束縛と同じ名前、束縛と同じ名前の量化は、`update` の `let` と同じ `shadows another name`。量化の名前の検査は束縛が見える範囲（ガード、`when` の条件、選択肢の実引数、`update`）で行う。引数の後の `includes` の実引数は束縛を読めないので、その中の量化は束縛と同じ名前を使える。同じ名前の `update` の `let` は、`update` から両方が見えて読む側が決まらないので `t: update binding e shadows a binding of t's guard; rename one` にした。取り込んだ操作が量化などで束縛する名前が束縛と同じ場合は、引数と同じく `t: read binds e, a binding of t's guard; rename one`。展開後は束縛の名前は残らず捕捉は起きないが、ソースを読む人には同じ名前が1つの操作の中で2つの意味を持つため、引数と同じ扱いにした。
- `let` は条件より前に書く。条件の後の `let` は `let bindings come at the start of guard, before its conditions` の構文エラー。`when` の条件の中の `let` は `a when condition cannot bind names; put let bindings at the start of guard` の構文エラー。選択肢ごとの束縛は、共通の `update` から見える範囲が決まらないため入れなかった。`update` と同じく、束縛の範囲を「その後のすべて」と読めるようにするため。
- 束縛の値の `if` は、それを読む代入の分岐として `branches` と `coverage` に出る。`binding` に束縛の名前が付き、位置は束縛の式を指す。`update` の `let` と同じ記録の仕組みに、ガードの束縛の定義と分岐を加えた。ガードの中で読む `if` は、従来どおりガードの分岐として数えない。
- 整数の比較の項に `#e` や整数のリテラルを束縛した名前を書くと、書き下した `#e` やリテラルとして読む（#266 のリテラルの実引数と同じ）。束縛の展開のままでは比較の項が値の形になり、`scope Int` のない基数だけのモデルで、手で書き下した版は SAT が答えるのに束縛の版は Alloy の生成が異常終了した（レビューでの指摘）。引数のない `derive n = #seen` も同じ扱いにした。#282 以前から、`n <= #S` は Alloy の生成が異常終了し、`n <= 2` と `n = 2` は Int の scope がないとして拒まれていた（main でも再現）。`=` と `!=` は、構文が左の項の先頭の字で整数の比較かを決めるので、左の名前が基数かリテラルの束縛か `derive` なら整数の比較として読む。`#seen + 1` のような算術は、書き下した版と同じく Int の scope が要る。
- 引数を取る `derive` の本体の中では、ガードの束縛は見えない。`update` の `let` と同じく、本体は引数とモデルの名前だけを読む。
- 束縛の式のエラー（名前の重なり、未知の名前、展開の大きさ）はその `let` の位置を指す。式の中の比較の項のエラーは、従来どおりその項を指す（`let` より細かい位置なので変えない）。同じ名前の `update` の `let` のエラーは `update` の `let` の位置を指す。`update` の `let` の式のエラーも同じ仕組みで `let` の位置を指すように直した（以前は `behavior` の行を指していた）。部品が読めない状態を `let` の式で読むエラー（`cannot read`）も `let` の位置を指す。束縛を展開した条件が構文の上限を超えるエラーは、ガードの条件ならその条件、`when` の条件ならその `when` の位置を指す。束縛のない操作のガードのエラーの位置は変えていない。
- レビューで、引数を取る `derive` と同じ名前を、ガードの `let`、`update` の `let`、`behavior` の引数に付けられることが見つかった（#282 以前から）。引数のない `derive` と同じ名前は `shadows another name` で拒んでいたので、引数を取る `derive` も同じエラーにした。

確認した結果: 変更前のバイナリは束縛を持つモデルをすべて `Type: unknown name let` で拒み、構文の試験 7 件と検査器の試験 3 件が失敗した。束縛の値の `if` の分岐の試験は、ガードの束縛を受け付けた後も分岐が0件で失敗した。変更後は、トレースの手（束縛をガード・条件・実引数・`update` で読み、束縛が先の束縛を読み、取り込まれる `read` も自分のガードで束縛する）と、`steps none` のインスタンスの部品の操作がガードで束縛するトレースを、手で置き換えたモデルと `--checker all` で比べ、参照評価器・explicit・rprob の判定・網羅・深さと SAT の `unsupported` の理由が一致した。`TraceDone` は深さ3で `reachable`、`deadlock --unless TraceDone` は `unreachable`。B を読む前に B を決める事象に変えると `TraceDone` は `unreachable`、`deadlock` は1手で止まる状態を返し、手で置き換えた版と JSON が一致した。`generate … ir` の出力は、どちらのモデルも手で置き換えた版と一致した。レビュー後に足した試験のうち、エラーの位置（束縛と `update` の `let`、大きすぎる条件と `when`）、`when` の中の `let` の構文エラー、引数を取る `derive` と同じ名前の拒否の4件は修正前に失敗した。選択肢をまたがない値1つの根拠の試験は修正前から通り、挙動を固定する。[回帰試験](../idealis-check/tests/guard_let.rs) · [構文の試験](../idealis-syntax/tests/guard_let.rs) · [トレース](../../fixtures/guard-let/trace.ideal) · [部品の操作](../../fixtures/guard-let/composition/trace.ideal)

## `scope steps` を深さの上限にする（#246）

書きたいモデル: 上限のない整数のカウンタ（`var n: one Nat`、`update { n = n + 1 }`）に `scope Int = 0..2, steps = 3` を付け、3つの状態の範囲で `invariant NonNeg { n >= 0 }` を確かめる。これまで `steps` は SAT だけが読み、SAT は整数を扱わない。参照評価器・explicit・rprob は状態が範囲を外れて `unknown`（`scope_exit`）になり、どの検査器からも答えが出なかった。Quint の `--max-steps` や TLC の `-depth` は、上限までの範囲で違反がないことを答える。

ユーザーの判断（2026-12-10）: `steps` を参照評価器・explicit・rprob でも深さの上限にする。上限の内側で範囲外の状態も違反もなければ `holds`（`bounded`、`steps: N`）。上限より前に終わる探索は `complete` のまま。上限の内側で範囲を外れれば `unknown` のまま。

比較した案: (a) `steps` を常に固い上限にする（TLC の `-depth` と同じ）。(b) まず全状態を探し、`unknown` に終わったときだけ上限で答え直す。例・仕様・fixture の224ファイルが SAT のために `steps` を書いており、(a) では、到達できる状態の深さが `steps` を超えるモデルの `complete` の答えと、`steps` より深い反例が `bounded` に変わる。(b) は `complete` に決まる答えを変えず、ユーザーの判断の3つの条件も満たすので、(b) を採った。

判断の基準: `bounded` の `holds`・`unreachable` は、初期状態を含む N 個までの状態のすべてが整数の範囲と宣言を守り、すべてを予算内に調べたときだけ出す。予算切れ・範囲外・宣言違反が上限の内側にあれば、元の `unknown` と `diagnostics` を返す。時相の問いは実行全体の性質なので、上限の内側だけでは答えない。`bounded` の答えは確定した判定ではなく、`expect` の合否にも数えない（SAT の `bounded` と同じ）。検査器の宣言（`supports`）は `complete` のままにし、答えの `coverage` がモデル自身の `steps` の `bounded` であることだけを許す。

各検査器の扱い: 参照評価器と rprob は、上限の最後の段の状態を展開しない探索をもう一度行う（`analyze_actions_within`、`analyze_safety_within`）。explicit（rtlc）は探索が逐次の幅優先なので、予算切れで止まった探索の到達深さから、違反のない段数を読む。`Scope` と `Declarations` の補助検査は、上限の答えのためには rtlc の深さの上限 `steps - 1` で走らせ、全状態の再探索を避ける。

確認した結果: 上のカウンタで3つの検査器が `NonNeg`・遷移の性質・`Declarations` に `holds`、到達しない条件に `unreachable`（いずれも `bounded`、`steps: 3`）を返した。`steps = 4` では範囲外の状態が上限に入り `unknown`（`scope_exit`）、上限の外の反例は `violated`（`complete`）、上限の前に終わる探索は `complete`、上限の内側の宣言違反は `unknown`、時相の問いは `unknown` のまま。[回帰試験](../idealis-check/tests/depth_bound.rs)

## 集合の上の和 `sum(x: S | e)`（0166）

書きたいモデル: 月ごとの金額 `rel amount: Month -> one Nat` と支払済みの月 `var paid: set Month` から、`invariant { sum(m: paid | m.amount) <= 7 }` や `total = total + sum(m: pending | m.amount)` を書く。現行構文では、月ごとに `(if { M1 in paid } then 1 else 0) + …` と手で展開するしかなく、月を足すたびに式が伸びる。TLA+ の再帰的な和や Quint の `fold` で書いた既存のモデルを、形を変えずに移せない。

束縛の形は `select(x: S | p)` にそろえた（ユーザーの判断、2026-12-10）。本体 `e` は束縛ごとに整数1つでなければ型エラーにする。和は束縛ごとに足すので、同じ値を持つ別の atom も数える（値の集合の和ではない）。空の `S` は0。

`select` と量化は sort 名しか束縛しないが、`sum` の `S` は atom の集合の式も受け付ける。上の動機の例が `paid` のような状態の集合を足すため。型検査が `S` の atom の sort を求めて構文木に記録する。`S` を外側の束縛の中で評価し、`x` を本体だけに束縛するので、`derive` の展開で `x` を改名しても `S` の名前は捕捉されない。`sum(x: T | if { x in S } then e else 0)` への書き換えは、この改名で `S` 中の外側の同名変数を捕捉しうるので採らなかった。

各検査器の扱い: 参照評価器は `S` を評価し、atom ごとに本体を足す。TLA+ には組み込みの fold がないので、sort の atom ごとに `IF a \in S THEN term(a) ELSE 0` を並べた和に展開する（`term` は本体を1つの整数に取り出す LET 演算子）。rprob も同じ展開を内部の数式で行う。Alloy（SAT）は対応外と答える。算術の範囲検査は、sort の atom 数 `n` と本体の値域 `lo..hi` から `min(0, n*lo)..max(0, n*hi)` を和の値域とする。参照評価器の条件数の見積もりは、量化と同じく本体の条件数に sort の atom 数を掛ける。

確認した結果: 月 M1..M3（金額1・2・4）の台帳を `sum` と手で展開した版の両方で、参照評価器・明示検査器・rprob が7問とも同じ判定を返した。同じ値の重複、空の集合、ガード・`derive`・遷移の性質、sig の atom、生成 IR の往復も照合した。[回帰試験](../idealis-check/tests/sum.rs) · [型と範囲の試験](../idealis-syntax/tests/sum.rs)

## `eventually always` と操作のグループの公平性（0166）

既存の TLA+ モデルを書き直すと、`<>[]P`（ある時点から先ずっと成り立つ）と
`WF_vars(A \/ B)`（どれかの操作が有効であり続けるなら、どれかが起きる）を表せず、
モデルの形を変えていた。構文はユーザーが決めた（2026-12-10）。

`eventually always 名前 { P }` は TLA+ の `<>[]P`。`with`・`expect`・引数の位置は
`eventually` と同じ。公平な実行のうち、`P` が偽になる状態を無限回通るもの（循環）か、
`P` が偽の状態で止まり続けるものが反例になる。`always` は予約語にしない。直後が
`{`・`(`・`with`・`expect` なら、従来どおり `always` という名前の性質として読む。

`weak (a | b)` と `strong (a | b)` は、モデルの `fairness` と性質の `with` に書ける。
グループは、どれかのメンバーが（状態を変える1歩で）有効なら有効、どれかが起きれば
起きたと数える。メンバーが1つのグループは `weak a` と同じ。`WF(A \/ B)` と
`WF(A) /\ WF(B)` はどちらも他方を含まないので、別の仮定として書き分けられるようにした。

- 重複の判定は操作の集合で行う。`weak (a | a)`、`weak (a) weak a`、
  `weak (a | b) strong (b | a)` は `duplicate fairness` の型エラー。`weak a weak (a | b)`
  は `WF(A) /\ WF(A \/ B)` で、どちらか一方とも意味が違うので受け付ける。
- グループのメンバーに `(*)` は書けない（構文エラー）。`weak (a(*) | b)` は `a` の
  引数の組ごとに `b` と組んだ規則になり、読み手が想定しそうな「引数ごとの進行」とも
  「操作全体の進行」とも一致しない。メンバーが増えると規則の数も掛け算で増える。
  引数ごとの公平性は従来どおり `weak a(*)` を単独で書く。
- IR では `eventually always` を `"always": true`、グループを最初の操作の `action` と
  残りの `or` で表す（`{"kind":"weak","action":"left","or":["right"]}`）。どちらも
  省略時は従来の IR と同じ。

明示検査器は `<>[](P)` と `FairGroup_i == 型の条件 /\ (A \/ B)` に写す。rprob は
公平な強連結成分のうち `P` が偽の状態を含むものを探し、その状態を循環の入口にする。
グループは1つの規則として、メンバーのどの遷移でも有効・実行と数える。参照評価器の
循環の検査（外部検査器と rprob の反例の再生）も同じ意味で数える。参照評価器の検査と
SAT は従来どおり時相の問いに対応しない（`unsupported`）。

TLC 1.8.0 で同等の TLA+ を検査し、idealis の明示検査器・rprob と同じ判定を得た。
idealis の明示検査器が生成した TLA+（グループと `<>[]` を含む）も TLC で同じ判定になった。
[回帰試験](../idealis-check/tests/persistence_and_groups.rs)

| モデル                          | 性質と公平性                                          | TLC      |
| ------------------------------- | ----------------------------------------------------- | -------- |
| 交互に有効になる2操作と切り替え | `<>done`、`WF(toggle) /\ WF(left \/ right)`           | holds    |
|                                 | `<>done`、`WF(toggle) /\ WF(left) /\ WF(right)`       | violated |
|                                 | `<>done`、`WF(toggle) /\ WF(left)`（1要素のグループ） | violated |
|                                 | `<>done`、`WF(toggle) /\ SF(left \/ flip)`            | violated |
|                                 | `<>done`、`WF(toggle) /\ SF(left) /\ SF(flip)`        | holds    |
|                                 | `<>[]done`、`WF(toggle) /\ WF(left \/ right)`         | holds    |
|                                 | `<>[]done`、`WF(toggle) /\ WF(left) /\ WF(right)`     | violated |
| 点滅する明かりと固定            | `<>lit`、`WF(toggle)`                                 | holds    |
|                                 | `<>[]lit`、`WF(toggle)`                               | violated |
|                                 | `<>[]lit`、`WF(toggle) /\ SF(latch)`                  | holds    |
|                                 | `<>[]lit`、`WF(toggle) /\ WF(latch)`                  | violated |
|                                 | `<>[]lit`、公平性なし                                 | violated |
| 明かりを消して止まる            | `<>[]lit`、`WF(stop)`                                 | violated |
|                                 | `<>[]done`、`WF(stop)`                                | holds    |
| 2人の利用者の確定と取り消し     | `\A c : <>[](c \in done)`、`WF(\E c : settle(c))`     | violated |
| 同上（取り消しなし）            | 同上                                                  | holds    |
|                                 | 同上、公平性なし                                      | violated |

## リストの末尾の区切りと複数の束縛（0164）

カンマで区切るリストはすべて末尾のカンマを受け付ける。レコードの宣言では通るのに
構築では構文エラーになる不一致が、0157 で読み手の失点の原因になった。`enum` と
`variant` は先頭と末尾の `|` を受け付け、選択肢を1行に1つ並べられる。末尾の `|`
の後にはトップレベルの宣言の始まりかファイルの終わりが来る。

量化子 `all`・`some` は `x: A, y: B` と `x, y: T` で複数の変数を束縛する。構文解析で
変数ごとの入れ子の量化に展開するので、IR と各検査器は変わらない。束縛の後のカンマは
次の束縛で、本体の後のカンマは従来どおり条件の区切り。`select` は1つの値の集合を返す
ので束縛は1つのまま。

## 期待する判定をモデルに書く（0164）

`invariant X expect violated` のように、性質の名前の直後に期待する判定を書く。
既知の不具合を残したモデルや、到達しないことを確かめる性質の意図が、コメントではなく
検査器に渡る。既定は `reachable` が `reachable`、ほかが `holds`。`idealis-check` の
通常の実行は、期待に反する確定した判定で終了コード1になる（それまでは検査器の不一致
だけが1だった）。仕様の `claim` は、モデルの期待（既定を含む）と同じ判定を書く。
食い違いは D4 で報告する。期待は IR には載せず、ソースから読む。

## 部品の構成を `.ideal` で書く（0164）

[worker-microblog の構文案](../../examples/model-patterns/worker-microblog/composition.md)を採り、
`export`、`import`、`export model`、`port read`、`instance`、`connect`、名前空間つきの
参照（`east.head`）を実装した。既存の12の構成を表すため、次を加えた（ユーザーの判断、
2026-12-08）。名前を挙げない `import "./f.ideal"` で断片を同じモデルに加える。
`port write` を設け、構成のモデルの共有変数に `connect` する（書き込みは共有変数ごとに1つ）。
部品の契約を部品の中の `guarantee`・`assume`・`exercise` に書く。公開操作は部品の
`export behavior`。仕様・辞書・翻訳の要件は構成のモデルの `specification = "…"`、
`dictionary = "…"`、`localization { … }` に書く。

構成は `.project.json` と同じ結合の手順に写すので、所有権、ポートの形、書き込みの一意性、
契約の検査は旧形式と同じ。部品の本体は、`@` の代わりに部品の中で宣言した名前と
ポートの名前を置き換える。レコードのフィールドと同じ名前を部品の中で宣言すると、
置き換えが曖昧になるのでエラーにする。読み取りのポートは、ほかの部品の状態にもつなげる。
`.project.json` と `.component.json` は旧形式として読み込みを残す。

examples の12の構成を書き直した（S5）。断片を並べるだけの7つは名前を挙げない `import` だけで書ける。
二つの構成が同じ断片の性質を共有し、構成ごとに期待判定が違う場合（`library-membership` の
`BorrowRequiresActive`、`worker-locks` の `Deadlocked`）、構成の側から取り込んだ性質の `expect` を
言い直す書き方がなかった。今は `model_gate.rs` に終了コード1として理由付きで記録している。
0166 の `config` の `expect { east.Inv violated }` で書けるようになった（下の節）。

### 構成の名前の範囲と `explain` の位置（#227）

#225 のレビューで見つかった構成の隙間を、次のように決めた。

- `explain` の実行時の説明は、結合したモデルの行ではなく、部品のファイルと元の行を指し、抜粋は元の行をそのまま示す。インスタンスの名前は構成のモデルでの書き方（`east.commit`、`east.head`）で書く。JSON の `file`・`line`・`excerpt`・`subject`・`trace` も同じ。結合したモデルの名前（`east_head`）は利用者のどのファイルにも現れず、探せないため。構成の外のファイルが自分で書いた名前はそのまま残す。
- レコードのフィールドは、構文の層と同じく宣言の直後の括弧だけから読む。`data Level = Nat` は後ろの別の宣言の括弧を読まず、フィールド `value` を持つ。`variant` のペイロードは位置で書き、`sig`・`entity` はフィールドを持たないので、集めるものはない。部品の中の型の宣言は #279 で誤りになる。
- 部品の量化と式の束縛（`all`・`some` の変数、`select`・`sum` の変数、`let`）は、結合したモデルの宣言（`var`・`rel`・`derive`、型、`enum`・`variant` のメンバー、`sig` の名前つきのメンバー）と同じ名前のときだけ、インスタンスの接頭辞を付ける。束縛と、その有効範囲で束縛を読む名前（`.` の右の `owner.p` を含む）を置き換える。その名前がレコードのフィールドでもあれば、`.` の右の使用は左辺の型でしか読み分けられないのでエラーにする。
- 束縛・有効範囲・使用の位置は、構文の層の解析器が結合したモデルを型検査の前に読んで返す（`idealis_model::binders`）。構成の側は返された位置を元のファイルの位置に戻して置き換えるだけで、構文の規則を持たない。以前は構成の側の字句の走査が解析器の規則（`#` の名前、`entity` の説明、`eventually always`、有効範囲、型つきの組、空白の違い）を写していて、#291 のレビューで食い違いが 3 回見つかったため、規則を一か所にした。結合したモデルが構文として読めないときは何も置き換えず、誤りは通常の読み込みが元の位置で示す。`explain` が指す操作の `guard` の行も、テキストを探さず解析器が記録した位置（`LocatedModel::guards`）を使う。
- 操作と性質の引数も、部品の外の名前と同じならインスタンスの接頭辞を付けた内部の名前（`a_r`）で結合し、型検査と各検査器はその名前を使う。書いた名前（`r`）は表示用の情報としてモデルに残し（`Model::written_parameters`）、利用者が読む出力と束縛するものはすべて書いた名前を示す。`explain` の本文と JSON の `subject.arguments`・`trace[].arguments`、`witness` と検査器の反例のコマンド、`dead-code`・`coverage` の `args`、`validate` の要求、`generate` の束縛（`--public` を含む）と JSON Schema がそれに当たる。IR は引数の `name` に内部の名前を、任意の `written` に書いた名前を持つ。IR の読み込みは `written` を型に使わずに引き継ぐので、宣言と同じ名前の引数を拒む規則は変わらず、`written` のない古い IR もそのまま読める。内部の名前は `a_r` が空いていればそれ、部品が書いた名前か構成の宣言と重なれば `a_r_1` のように番号を足して選ぶ。置き換えるのは解析器が束縛を読む範囲だけで、引数なら宣言の残りとその操作を `on` で挙げる `transition`、量化なら自分の組の範囲より後（`all p: A, q: B` の `B` と本体）、`select`・`sum` なら範囲より後の括弧の中、`let` なら値より後の宣言の残りに限る。引数の型と量化の自分の範囲（`b(p: p)`、`all p: p | …` の二つ目の `p`）は型の名前のまま残す。`#p` と `#H1` は `p` と `H1` と同じ名前として扱う。`when … includes` の選択肢の操作は、元の操作の引数の書いた名前を引き継ぐ。IR は同じ宣言の二つの引数が同じ名前で見える `written` を拒む（ソースからは生じない）。一つの操作の引数は一つの宣言から来るので、書いた名前どうしは衝突しない。束縛は操作ごとにコマンドのフィールドや関数の引数を分けるので、別の操作の同じ名前（`a_bump` と `b_bump` の `r`）も衝突しない。idealis の制限で利用者のモデルを縛らないため、引数を誤りにする案（#291 のレビューの途中の版）は取り下げた。すべての束縛に接頭辞を付ける案は、衝突のない構成で公開の名前が変わるので採らなかった。構成に宣言を足しても、部品のコマンドと操作の公開の名前は変わらない。
- `connect` の右辺の名前が部品の外の `var`・`rel`・`derive` でなければ、`connect` の行で `unknown state NAME` とする。以前は部品の中の使用位置で `unknown name` になった。
- `instance` が指せるモデルは、構成のファイルが宣言したもの、名前を挙げて `import` したもの、名前を挙げない `import` で加えたファイルのものに限る。部品はファイルと名前の組で区別するので、別々のファイルが同じ名前のモデルを `export` してもよい。構成のファイルに同じ名前の別のモデルが二つ見えると、後の `import` の位置で `duplicate model NAME` とする。

確認した結果: 変更前はそれぞれ、`explain` が `system.ideal:28:1` と `guard { east_head < 9 }` を示し、`data Level = Nat` と後ろの `fact` で `seen is both a record field and a name of Delivery`、`var r` への `connect` で `storage.ideal:18:3: Type: r shadows another name`、`connect … <- nosuch` で `delivery.ideal:14:3: Type: unknown name nosuch` になり、`import` していない `Delivery` の `instance` は読み込めた。構成の状態・型・メンバーと同じ名前の引数は、内部の名前に置き換えたあと、`generate typescript --public` が `readonly a_r: Request`、`explain` が `a.bump(a_r = R2)`、`witness` が `"a_p": "P1"` を示した。変更後は `storage.ideal:10` と `guard { head < 9 }`、`east.commit(request = R1)` を示し、部品の量化の変数と同じ名前の状態・型・メンバーを持つ構成は手で結合したモデルと `--checker all` で同じ判定を返し（変更前は `a cannot read p`、`a_TwoGiven` の誤った `unreachable`、`join of different sorts`）、引数の場合も手で結合したモデルと同じ判定を返して、どの出力も `r` と `p` を示し、IR を読み直した検査も同じ判定と名前を返す。`nosuch` は `system.ideal:12:1: unknown state nosuch`、`Delivery` は `system.ideal:9:1: unknown model Delivery` になった。解析器の位置に移す前は、構成の `q` と同じ名前の `all p: Person, q: Person | q = q` が `comp.ideal:7:3: Type: q shadows another name` になり、`guard` のない `behavior  bump ()` の後に字下げした `behavior idle()` があると、`bump` の説明が `idle` の `guard` の行（9 行目）を指した。移した後は手で結合したモデルと同じ判定を返し、`bump` の宣言の行（5 行目）を指す。`examples/` と `fixtures/` の単独で読める 188 のモデルでは、解析器が返す 485 の束縛とその使用を書き換えても、型検査したモデルは書いた名前に戻すと元と同じになる。構成では、部品の束縛と同じ名前の `var` を構成に足しても読み込め、足した `var` を除くと元と同じモデルになる。[構成の試験](../idealis-check/tests/composition.rs) · [束縛の全数の試験](../idealis-check/tests/binder_corpus.rs)

## 一つのモデルに複数の検査構成を書く（0166）

外部の TLA+ モデルは、一つのモジュールに複数の `.cfg` を持ち、定数と性質の期待を
構成ごとに変える。Quint も一つのファイルに複数の `main` を置く。idealis では
構成ごとにモデルを複製し、`fact` と `scope` だけを変えていたので、性質を書き直す
たびに写しがずれた。構文は `config` ブロックに決めた（ユーザーの判断、2026-12-10）。

```text
config naive  { atomic = false, cap = 1, scope Handler = 2, Int = 0..3 } expect { NoOverDelivery violated }
config atomic { atomic = true,  cap = 1, scope Handler = 2, Int = 0..3 }
```

実装で決めた細部は次のとおり。

- 固定は `rel = 値`（`no rel` も可）か、列挙型から始まる二項の `rel` の
  `Member.rel = 値`。メンバーごとの固定はすべてのメンバーを要求し、
  `rel = M1 -> v1 + M2 -> v2 + …` に集める。一部だけ固定すると、残りを空にする
  （多重度に反する）か `fact` で絞り込む（全部分集合を列挙する）かのどちらかになる
  ので、誤りにした。これで固定はすべて `fixed_initial_values` の束縛になる。
  `var`、`rel` でない名前、等式でない条件、同じ `rel` の二重の固定は、その固定の
  位置で誤りにする。
- `scope` は固定の後に書き、モデルの `scope` を丸ごと置き換える。`scope` を書かない
  構成はモデルの `scope` を使う。構成があるとモデルの `scope` 行は省ける。宣言の型検査は、
  各構成の個体数の最大と最初の構成の整数範囲で一度行い、その後で構成ごとに固定と範囲を
  検査し直す。必要な個体数がない構成は、その構成の位置で `config X: no scope for S`。
- 構成の名前は宣言とは別の名前空間（`config atomic` と `rel atomic` が並べる）。
  同じ名前の構成は誤り。
- `expect { 性質 判定 }` はその構成だけ期待を上書きする。性質の種類に合わない判定、
  未知の性質、二重の期待は位置つきで誤りにする。構成のモデルでは `east.Inv` が
  `east_Inv` に置き換わるので、部品の性質の期待も構成で書き直せる（0164 では書けなかった）。
- IR には構成を載せない（期待も載せていない）。`generate ir --config X` は構成 X を
  下ろした構成なしのモデルを出す。IR を検査した判定は `--config X` と一致する。
- 構成のモデルの読み取りポートは、構成で固定する `rel` にもつなげる。書き込みポートは
  従来どおり共有変数だけ。
- CLI: 通常の実行はすべての構成を検査し、JSON の問いに `config` を付ける。構成のない
  モデルの JSON と終了コードは変えない。`--config X` で一つを選ぶ。`capabilities`・
  `witness`・`witness-step`・`dead-code`・`generate` は構成のあるモデルに `--config` を
  要求する。`coverage`、`deadlock`、`branches`、`explain`、`contracts`、仕様の検査など
  ほかのコマンドは構成のあるモデルを受け付けない（分岐の位置や仕様との対応を構成ごとに
  分ける設計が要るため）。

**検証。** 3構成の FrequencyCap で、`naive` は `NoOverDelivery` が深さ4で `violated`、
`atomic` は両方の性質が `holds`、`bound`（Handler 3）は `NoOverDelivery` が `violated`、
`BoundedOverDelivery` が `holds`。参照評価器、explicit、rprob が一致し、SAT は整数を
扱わない既存の理由で対応外。整数のない構成のモデルでは SAT を含む4つが一致した。
`Run -> one Nat` をメンバーごとに固定し `scope Int = 0..12` にしたモデルは、
固定値として束縛され、状態数1,000の予算で判定が終わる。構成のモデルでは、`strict` が
`east_WithinCap` を満たし、`loose` が `expect { east.WithinCap violated }` どおり破る。
0164 の基準（`verdicts.json`）との不一致は0件。
[例](../../fixtures/configs/frequency-cap.ideal) · [CLI の回帰試験](../idealis-check/tests/configs.rs) · [固定値の試験](../idealis-semantics/tests/configs.rs)

## 一つのファイルに複数のモデルを書く（#248）

外部の仕様は一つのファイルに複数のモジュールを持ち、それぞれに実行の構成を持てる。
`config`（0166）は一つのモデルの複数の構成を書けるが、複数のモデルは書けなかった。
2つ目の `model` は `unexpected "model"` になり、書き直すとファイルを分ける必要があった。
複数の `model` を許し、それぞれを別に検査し、`--model NAME` で一つを選ぶ方針に決めた
（ユーザーの判断、2026-12-10）。共有の範囲は未定だったので、次のように決めた。

- **区切り。** `model 名前` の行から次の `model` の行（または終端）までが一つのモデル。
  `{ }` で囲む新しい構文は作らない。従来の一つのモデルのファイルがそのまま一つ目の
  モデルになり、構文の変更が要らないため。`export model 名前 { … }` は部品で、区切りに
  数えない。
- **共有するもの。** 最初の `model` より前の宣言だけを、すべてのモデルが共有する。
  書けるのは型（`enum`・`type`・`sequence`・`variant`・`record`・`data`・`sig`・`entity`）
  だけ。`var`・`rel`・`fact`・`init`・操作・性質・`scope`・`config`・`rule`・
  `description` などは、その宣言の位置で `var before the first model: …` の構文エラーにする。
  状態や定数を共有させると、各モデルの `config` の固定や `scope` との関係、
  モデルごとの説明（断片ごとに1つ）の検査をモデルの間で決め直す必要がある。型だけなら
  各モデルに同じ宣言を置くのと同じ意味になる。モデルの間（あるモデルの後）に書いた宣言は
  前のモデルのもので、ほかのモデルからは見えない（`unknown name`）。
- **import / export。** `import` は書いた位置のモデルのもの。最初の `model` より前に書いた
  `import`・`export model 名前 { … }`・`export` 付きの型、`dictionary`・`specification`・
  `localization` は共有する。`instance`・`connect` は部品の状態を持ち込むので、モデルが
  複数あるファイルでは最初の `model` より前に書くと誤り（モデルが一つのファイルでは従来どおり
  許す）。合成のモデルと普通のモデルを同じファイルに並べられる。`--model` はコマンドに渡した
  ファイルだけを選ぶので、モデルが複数あるファイルを `import` で取り込んだり
  `.project.json` の断片にしたりはできない（`unexpected "model"`）。ほかのファイルのモデルを
  名前で取り込む構文は作らない。
- **実装。** 読み込みの入口で、選んだモデルのソースを作る。共有の宣言と選んだモデルの
  区間を残し、ほかのモデルの区間を同じバイト数の空白（改行は残す）に置き換える。位置は
  元のファイルの行と列のまま。パーサーは `model` の行より前に型があるとき、行のトークンを
  先頭に移して読む（トークンの位置は元のまま）。これで合成、辞書、生成、分岐の位置など、
  一つのモデルを読む既存の経路を変えずに使う。チェッカー、IR、生成コードは一つのモデルを
  受け取るので変更はない。IR はモデルごとに出す（`generate ir --model NAME`）。
- **CLI。** 通常の実行はすべてのモデルを、構成があれば各構成で検査し、モデルが複数ある
  ファイルでは JSON の各問いに `model` を付ける。`--model NAME` で一つを選んだときも付ける。
  期待に反すれば終了コード1で、標準エラーは `モデル: 構成: 性質: …`。モデルが一つの
  ファイルの出力は変えず、`--model` はその名前のときだけ受け付ける（ほかは
  `no model X; the file has model Y`）。モデルが複数あるファイルでは:
  - `--config` と `--question` に `--model` が必要（構成名と性質名はモデルごとの名前空間）。
  - モデルを読むほかのコマンド（`capabilities`・`witness`・`witness-step`・`dead-code`・
    `coverage`・`deadlock`・`branches`・`explain`・`generate`・`refinements` など）は
    `--model` を要求する（`the file has models A, B; choose one with --model NAME`）。
    これらは一つのモデルを答えるため、モデルごとの報告の形を新しく決めずに済む。
  - モデルを読まないコマンド（`text-lint`・`spec-*`・`traceability`・`law-check`・
    `component`・`checker-verify`・`record-itf`）は `--model` を拒否する。仕様から参照する
    モデルのファイルは一つのモデルのまま（複数のモデルを参照する書き方は未定）。
  - `--model` と `--config` は組み合わせられる。構成の要否は選んだモデルで決まる。

**検証。** [2つのモデルの例](../../fixtures/models/two-lights.ideal) で、`Switch` の
`StaysRed`（`expect violated`）が深さ1で `violated`、`TurnsGreen` が `reachable`、`Steady` の
`red`・`green` の `Unchanged` が `holds`。参照評価器、explicit、SAT、rprob の4つが一致した。
合成と並べた例では、`Counters` の `strict` が `east_WithinCap` を満たし、`loose` が破り、
`Plain` の `Done` が `reachable`（SAT は整数の既存の理由で合成のモデルに対応外）。
ほかのモデルの名前を参照すると、元のファイルの行で `unknown name` になる。0164 の基準
（`verdicts.json`）との不一致は0件。
[CLI の回帰試験](../idealis-check/tests/models.rs) · [構文の試験](../idealis-syntax/tests/shared.rs)

## 業務の値を `data` で定義する

Souther の `data` は基底型を包む名前付きの型と、複数フィールドの値を同じキーワードで宣言する。貸出や決済では、同じ自然数を使う金額と手数料を引数やフィールドで区別したい。[Souther の data](https://zenn.dev/kawasima/articles/souther-essentials#data-で業務データを定義する)

`data Amount = Nat` は `value: Nat` を持つ型として扱い、`Amount(1)` で構築し `amount.value` で読む。`data Request = { amount: Amount, fee: Fee }` はフィールド付きの値。どちらも既存のレコードの値表現に落とし、IR には `data` の形を保持する。これで既存の IR 評価と生成コードを再利用し、TypeScript の生成型にも業務型の区別を持たせる。試作の値域には既存の有限型を使う。

**検証。** 支払額と手数料を入れ替えたモデルは型検査で拒否した。正常な支払申請の到達経路はソースと IR で一致した。生成した TypeScript で手数料から支払額への代入を拒否し、支払額のデコーダーが負の値を拒否することを確認した。[支払申請のモデル](../../examples/model-patterns/payment-data/payment.ideal) · [回帰試験](../idealis-check/tests/data_types.rs)

## 値の成立条件を `data ... where` に書く

支払申請の例では、手数料が支払額以下であることを受付操作の `guard` で確認している。この関係を申請そのものの成立条件とするなら、型の定義から読めて、別の操作や外部入力から作るときにも同じ条件を使える必要がある。そこで、試作する文法を `data ... where` に決める。

```ideal
data Amount = Nat where { value <= 1000 }
data Fee = Nat
data Request = { amount: Amount, fee: Fee } where { fee.value <= amount.value }
```

`where` は構築する値のフィールドを参照する。単一値を包む型では `value`、レコードでは `amount` や `fee` がそのフィールド名になる。`scope` は検査時の有限な探索範囲を指定する。`FeeFor(amount)` のように値で索引付けされた型は、手数料を単独で渡した先まで元の支払額との関係を型で追う場合の候補とする。

**実装時の確認。** 支払額は 1000 と 1001、支払額が 100 のときの手数料は 99・100・101 で、境界の前後を検査する。ソースと JSON IR の探索結果が一致し、生成した入力検証が同じ成立条件を適用することを確かめる。PBT では成立条件の境界を、妥当な値を作るテストと不正入力を拒否するテストに使う。

**試作で確認した範囲。** 数値フィールドと整数リテラル、または二つの数値フィールドの比較を連言で書ける。参照評価器は探索・入力の読み取り・状態への保存で述語を使う。スコープ内の値で保存時の述語に違反した場合は `Declarations` の違反になる。述語は JSON IR に保持する。型の境界テストは `scope` を足場に値を組み立て、リテラル上限の前後は探索範囲外でも入力デコーダーに渡す。[範囲付きの支払申請](../../examples/model-patterns/payment-data/payment-refined.ideal) · [回帰試験](../idealis-check/tests/data_types.rs)

**TLA+ と rprob への変換。** TLA+ は比較式で値の候補集合を絞る。rprob は既存のビット表現と番号表現に有効な値の一覧を持ち、引数と初期状態に使う。両方とも型で失格した更新値を表現できるようにし、整数がスコープ外に出た場合は `Scope`、スコープ内で型の条件を外れた場合は `Declarations` を使う。支払申請の `0..2` では参照評価器・TLA+ 経由の明示検査・rprob の判定が一致した。TLC 1.8.0 は正常版で7状態を全探索し、手数料超過の更新とスコープ逸脱の更新をそれぞれ1手目で検出した。rprob の引数の番号と到達経路は、値をビットと番号の両方で表す条件で参照評価器と照合した。[回帰試験](../idealis-check/tests/data_types.rs)

**型の値域を SMT で検査する。** 型の範囲を狭めてモデル検査が空になったとき、型が矛盾したのか、探索範囲に値がないのかを区別したい。`idealis-check refinements` は同じ `where` を使い、数学的な整数域と `scope Int` 内の両方について rusmt に値の存在を問う。`Nat` の非負条件と入れ子の制約を含める。得られた値はアダプターの JSON 形式で返し、到達可能性の判定は既存のモデル検査に任せる。[回帰試験](../idealis-check/tests/refinements.rs)

## SAT の経路長と整数幅を共通文法から外す

有限モデルの個体数と整数域は `scope` に置く。SAT の経路長は実行時の `--sat-steps`、既存モデルにある指定、SAT の既定値4の順に決める。既定値はソースや IR に補わず、検査結果の coverage に実際の値を出す。リテラルと要素数が必要とする整数幅は、Alloy への変換で4または5ビットを選ぶ。対応外の範囲は SAT 側の診断にする。

`#Member <= 8` は追加の整数域なしで参照評価器と SAT で検査できる。リテラル16や経路長40を指定したモデルでは、参照評価器は検査でき、SAT は対応外の理由を返す。Rust の予約語も型検査に加えず、生成先の識別子だけを変換して JSON の名前はモデルに合わせる。[回帰試験](../idealis-check/tests/portable_syntax.rs)

## 処理系の用語辞書に入出力を宣言する

Pkl で用語の説明は書ける。処理系の入出力を説明文だけに置くと、成果物の改名で参照が切れたことや、どのツールが成果物を使うかを機械的に確認しづらい。用語辞書の正本を `vocabulary "tla-toolchain" { ... }` に置き、`term` の `input`、`output`、`compared_with` に宣言済みの用語 ID を書く。

汎用の関係を増やす案と比べ、試作は入力・出力・比較先に絞る。入力は言語か成果物、出力は成果物、比較先は同じ種類のツールとする。辞書から従来の仕様 JSON の用語を生成し、既存の ID と日英の定義を引き継ぐ。処理系を実行するモデルは既存の検査経路で扱う。

**検証。** 未宣言の ID、種類違い、同じ参照の重複を拒否する。TLA+ 処理系の辞書で `safety-program` を逆引きし、生成側が `rtla-compiler`、利用側が `rtlc` になることを確認する。[辞書の回帰試験](../idealis-spec/tests/vocabulary.rs) · [処理系の辞書](../../spec/toolchain.spec.ideal)

**モデルへの接続。** 用語辞書の `kind` に個体型・状態・固定関係・操作・性質を加え、マニフェストの `dictionary` から辞書ソースを直接読めるようにする。JSON 辞書と同じ束縛検査を通す。貸出の辞書は一つの `.ideal` を正本にし、形式モデルはソースを、Pkl は生成した仕様 JSON を参照する。

## 用語辞書を先に書き、モデルから用語 ID を参照する

辞書からモデルのファイル名と宣言名を指す方式では、モデルを改名しても規則の検査が通り、辞書の参照切れが残ることを貸出例で観測した。辞書は用語 ID、分類、名前、定義を持ち、モデルに `term "active-member" for activeMembers` を置いて対応を逆向きにする。辞書の選択は接続ごとのマニフェストに置く。同じ辞書を複数の接続で使える。

説明文を `.ideal` に複製する案と比べ、用語の定義を一か所で変更できる。任意の自然言語を式へ自動変換する案と比べ、どの状態や操作が用語を表すかを作者が明示できる。存在しない用語、消えた宣言、辞書の分類と宣言の分類が違う場合は診断する。IR には用語 ID と解決後の宣言名を運ぶ。

**検証。** 未登録の ID、存在しない宣言、分類違いは束縛を書いた行で拒否する。貸出の同じ辞書を直接参照と通知経由で読み、通知経由のモデルでだけ「貸出側が有効と把握している会員」が状態に結び付くことを確認する。[辞書の回帰試験](../idealis-check/tests/dictionary.rs) · [貸出の例](../../examples/model-patterns/library-membership/README.md)

## 個体型の説明を複数行・複数言語で書く

`//` の行コメントはすでに使える。用語として生成物に残す文章は `entity Account description = """…"""` に置く。翻訳がある場合は `description = { en: "…", ja: """…""" }` とし、同じ個体型にまとめる。コメントを抽出する案では翻訳と宣言の対応を検査しづらく、言語ごとに宣言を分ける案では型名を繰り返す必要がある。

旧表記の `entity Account "…"` は言語指定のない説明として読む。言語タグは小文字に正規化し、同じ言語の重複を拒否する。`default` は言語指定のない説明を翻訳と併記したい場合に使う。翻訳は IR に保持し、既存の平坦な用語集に加えて、全言語を取得する出力を設ける。探索と型の意味は説明の追加で変わらない。

**検証。** 構文テストでは CRLF を含む複数行、言語タグの正規化と重複拒否、本文に含まれる `//` と `*/` の扱いを検査する。CLI テストでは同じ用語集がソースと JSON IR から得られることを確かめる。[構文テスト](tests/entity.rs) · [IR テスト](../idealis-check/tests/ir.rs)

## `behavior` に `guard` と `update` を設ける

初回実装の振り返り。評価 0110 では Souther が表の構文の候補に残った。Souther の入出金モデルでは `behavior` が操作に名前を付け、`guard` が操作を許す業務ルールを示す。Idealis の `action` では条件と更新が同じブロックに並び、更新は左辺のプライムで見分ける。まず操作を許す条件と変更する状態が見分けられる構文を試した。[評価 0110](../../evals/iterations/0110-more-candidates.md) · [Souther の入出金モデル](../../evals/experiments/surface-languages/souther/bank.sou)

| 案                                                       | 判断                                                                                                             |
| -------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `behavior` を `action` の別名にする                      | 操作の名前は読みやすくなるが、条件と更新を見分ける手がかりは従来と同じ。                                         |
| `behavior` 内で `guard { … }` と `update { … }` を分ける | 採用。既存の `Action` が持つ条件と代入にそのまま対応する。複数の条件と代入も、一つずつのブロックにまとめられる。 |

`update` 自体が状態更新を示すので、左辺は `v = 式` とした。右辺はすべて遷移前の状態で評価し、代入は同時に反映する。ブロックはそれぞれ省略でき、両方ある場合は条件から先に読む順序にした。既存モデルとの互換性のため、従来の `action` を維持し、`behavior`・`guard`・`update` は宣言やブロックを読む位置でだけ構文として扱う。

**検証済み。** 変数を入れ替えるモデルで、ガードが偽になった後は遷移できず、更新されない変数が保持されることを確認した。旧構文と新構文で参照評価器の判定が一致し、Alloy と TLA+ の生成結果も一致した。README のロック取得モデルでも生成結果が一致した。[回帰テスト](tests/behavior.rs) · [ロック取得の例](README.md)

**未測定。** 条件と更新を分けることで、読み手が実際に業務ルールを見つけやすくなったかは未測定。評価 0110 の読みやすさの得点も未測定だったため、今回の採用理由は構文と既存の実行モデルの対応に置いた。

**判断の更新。** ゴールの証拠を採用判断に加えたため、この構文は評価中として扱う。対照は `action`。操作を許す条件と変更する状態を答える課題で両構文を比較する。[初回の評価課題](design.md#初回の題材は-behavior)

**仕様からの検査。** 自然言語の規則 `RMODEL-SWAP` を入れ替えモデルと構文比較テストに結びつけた。形式判定と実装検査は通過し、Jev のライブ判定と読みやすさは未測定。[0111 の記録](../../evals/iterations/0111-rmodel-spec-drift.md)

**Jev での再検査。** TypeSafe で入れ替え規則を比較したところ、矛盾 0.51 と支持 0.47 だった。同じ規則を含む対照の実行では支持 0.52 と矛盾 0.44 で、判定が割れた。参照評価器と実装テストでは仕様の動作を確認済み。読みやすさは評価中。[再実行の記録](../../evals/iterations/0111-rmodel-spec-drift.md#typesafe-api-での再実行)

**代理読み手の評価。** 入出金・ロック・セッションの三題材で Idealis の IR と14件の判定が一致した。TypeSafe の代理読み手は `action` が26/27、`behavior` が27/27。事前に定めた改善基準を満たしたが、差は一回答で人の読みやすさは未測定。この範囲の証拠を付けて `behavior` を引き続き使う。[0112 の評価](../../evals/iterations/0112-rmodel-readability.md)

## 個体を `entity` で宣言し、用語の説明を添える

実装前の判断。入出金モデルでは「口座」という用語と操作の引数の型が同じ識別子を指してほしい。自然言語の説明を別の用語表で管理する案、形式手法の語彙である `sort Account`、宣言に説明を添える `entity Account "残高を持つ口座。"` を比較した。ドメインの個体を直接表現し、同名の用語を再宣言する必要がない最後の案を採る。説明は省略できる。名前は既存の sort と同様に型・関係・scope から参照し、説明は Rust・TypeScript の型と用語集の生成に使う。

判定基準は、同じ識別子を二重宣言できず、誤記した型参照を拒否すること。旧構文と同じ意味で検査でき、IR を往復しても説明が保たれること。独立した Rust・TypeScript の実装を、入金・出金・拒否直後の状態で参照評価器に照合する。初回は idealis-check の JSON Lines 契約を使う。

**検証結果。** `sig` と `entity` は参照評価器・Alloy・TLA+ で同じ意味になった。重複した宣言、未定義の型参照、空の定義を拒否し、説明は IR の往復と Rust・TypeScript の型生成で保持した。入出金では初期状態と4操作直後の JSON スナップショットが両言語で一致し、2口座の有限範囲では、各言語で到達する25状態の操作候補900件を照合し、Idealis の参照評価器と一致した。TypeScript で出金の更新を省くと、2操作の照合で不一致を検出した。[入出金モデル](../../fixtures/rcheck/bank.model) · [スナップショット列](../../fixtures/rcheck/bank.trace.json) · [規則 RMODEL-ENTITY](../../spec/rmodel-design.md#rmodel-entity)

## 到達しない操作を検出する

実装前の判断。型が正しい操作でも、初期状態からどの許される遷移を辿っても条件が成立しないことがある。単に条件式を静的に調べる案と、参照評価器が実際に到達する状態で条件を調べる案を比較し、後者を採る。検査対象は操作ごとのガードの到達可能性。全探索で成立例がなければデッド、成立例が見つかれば到達可能、探索が途中なら未確定、初期状態が存在しなければ空とする。成立した操作の更新が多重度を破った場合は、既存の `Declarations` で別に報告する。

CLI は `idealis-check dead-code` とする。初期状態では条件が偽でも後から成立する操作、全く成立しない操作、矛盾した初期条件、予算切れを固定の例で区別する。Rust・TypeScript の照合はモデルが生成した操作と中間状態を対象とするため、実装の任意の分岐が未使用かは別途ソースの解析が必要。

**検証結果。** ロック解除後にだけ成立する `enter` は到達可能、条件が矛盾する `jam` はデッドと判定した。探索予算4では既に観測した `unlock` だけが到達可能で、残りは未確定。整数範囲から出る場合も、未観測の操作は未確定のまま。初期状態のない例は空と判定し、欠落のある IR は拒否した。入出金モデルの2操作はどちらも到達可能だった。[CLI テスト](../idealis-check/tests/dead_code.rs) · [規則 RMODEL-DEAD-CODE](../../spec/rmodel-design.md#rmodel-dead-code)

## 別ファイルの Lean 命題を oracle として照合する

実装前の判断。Idealis の文法で命題を書く案と、Lean のファイルをコマンドで明示して既存の状態表現を渡す案を比較した。最初は後者を採る。Idealis の参照評価器で有限の到達範囲を確認した後、設定と状態の JSON の組を Lean へ渡し、各組に対する命題を `decide` で判定する。偽になったときはその設定と状態を返す。空、予算切れ、範囲逸脱、プロトコルの不正、Lean の失敗を合格にしない。命題の証明範囲は Lean 側で記述したものごとに扱い、oracle の実行結果は渡した有限の観測に限って読む。

最初の対照は入出金。Idealis の上限だけを4から5へ変え、Lean 側の上限4を固定したときに残高5の反例を検出する。正常モデルでは全観測に対して成立することを確かめる。

**検証結果。** Lean 4.35.0 で、入出金モデルの25観測に対して命題が成立した。Idealis の上限だけを5にした対照は36観測となり、残高が `Account0 = 5`、`Account1 = 0` の状態を反例として返した。空のモデルと予算切れでは Lean の起動前に終了し、出力の件数不足と Lean の型検査エラーはエラーとして扱った。例の定理 `zeroInRange` は追加の公理に依存しない。[実行手順](../idealis-check/README.md#lean-snapshot-oracle) · [Lean の定義](../../formal/rmodel/Bank.lean) · [oracle の CLI テスト](../idealis-check/tests/lean_oracle.rs)

## 分割した仕様から業務ルール・選挙・境界テストを記述する

一つのファイルで用語の宣言と振る舞いを混在させる案、DSL に `import` を加える案、外側に順序付きのマニフェストを置く案を比較した。最初にマニフェストを試す。名前空間とスコープは一つに保ち、型の参照・重複と操作の意味は既存の Idealis で検査できる。ファイル単位の名前空間、依存関係、構文エラーの原本位置は今後の設計に残す。

出金の金額は既存の `record` で表し、業務上の最終結果は `enum` の値として状態に持つ。要求が受け付けられたかはガード、残高不足で確定したかは結果に対応する。値の制約は既存のガードに書く。将来、型自体に制約を持たせる案を比較するときは、生成先の型と境界テストに同じ制約を渡せるかを判断基準にする。

境界は比較式の形と、到達する状態での判定の差から導く二案を比較した。後者を試す。出金の整数だけでなく、Raft で票を一つ追加したときの変化も同じガードの判定で測れる。隣接整数を受け付けた後に確定操作の受付が分かれるときも境界にする。設定・操作・種類ごとに最初の組を採り、先行操作、受付の真偽、直後の状態を付ける。判定条件と実測は [計画](../../evals/plans/0113-linked-boundaries.md) と [結果](../../evals/iterations/0113-linked-boundaries.md) に記録した。この構成は試作として扱う。

**Go への展開。** Go では既存の型生成が出すモデル固有の interface を再利用し、生成テストへは型付きの factory を渡す。設定・コマンドは再生の入口でデコードする。TypeScript も生成プロパティがデコードの戻り値を factory に渡す形にそろえた。出金の両テストは同じ境界コーパスを使う。[使い方](../idealis-check/README.md#generated-go-interface-and-fuzz-test)

## Nat と演算範囲を区別する

Nat のために独立した有限範囲を宣言する案と、同じ整数スコープの非負部分を使う案を比べ、後者を試す。型名で金額や個数の符号を宣言でき、Int と Nat の比較は整数として共通に読める。引き算は正負を含む整数演算で、自然数の変数やフィールドへ格納するときに結果の範囲を確認する。これにより、残高不足をガードに書いた場合と、ガードの書き忘れで負の残高を作る場合を区別する。

列挙範囲と、数値表現の限界は別に検査する。参照評価器では符号付き64ビットの正確な計算を使い、TLC 向けには別の上限を適用する。式の範囲はガードに依存せず保守的に見積もる。実装を呼ぶ前の検証では型だけでなく設定・初期状態・ガード・遷移先を確認する。[計画](../../evals/plans/0115-nat-validation.md)

## 有限列と値付き variant を値にする

ログを位置と二項関係に手で展開する案と、順序を持つ値として宣言する案を比較し、後者を実装した。順序と重複は型、IR、観測に引き継ぐ。長さは宣言で制限し、添字は0始まり。範囲外の読み取りは空で、追加後に上限を超えて格納すると Scope で観測する。JSON では `$sequence` を使って集合の正規化と区別する。

variant はタグに対応する一つの値を持ち、複数項目は record にまとめる。値のないケースも宣言できる。Pkl の注文モデルからタグ・ペイロード・条件を IR に写し、二状態の性質は `omitted` に残す。

## 進行性と公平性を問いごとに指定する

到達可能性に公平性を暗黙に加える案と、時相の問いで仮定を明示する案を比較し、後者を実装した。`eventually` はいつか成り立つことを要求し、`leads_to` は前件を満たすたびに応答を要求する。既定の弱／強公平性を問い単位で上書きできる。引数を持つ操作の公平性は、引数のいずれかで実行された操作全体にかかる。永遠に待つ配信と、一時的に接続できる配信で公平性の差を測った。[評価 0116](../../evals/iterations/0116-structured-temporal.md)

## 遷移の直前と直後を一つの式で読む

前の式と後の式を別々のブロックにする案、プライムで後状態を示す案、式を `before(...)` と `after(...)` で包む案を比較した。前後の任意の式を同じ比較や条件に置けるよう、最後の案を試す。読み比べの対照にはプライムを使い、型検査後は同じ IR に正規化する。

`transition` は実行可能な操作の前後にかかる。操作が状態を変えない場合でも検査する。Idealis の明示的な操作と暗黙の待機を TLA+ で区別するため、実行した操作の後に内部のビットを反転させる。公平性は進行性の問いにかかり、遷移の検査はすべての有効な操作を対象にする。

出荷と再試行を二人の代理読み手が読み、どちらの表記も6問中6問正解した。差が出なかったため、明示表記は試作のままとする。[評価 0117](../../evals/iterations/0117-transition-readability.md)

発送の仕様から `ShippedStays` を参照するときは idealis-spec の既存の要件 ID と claim を使う。同じ操作列を各言語で比べるため、期待状態は Idealis の参照評価器から ITF に取り出し、生成したインターフェースを実装した各言語の観測と照合する。要件 ID とトレース形式は既存の仕様とテストの層に置く。[評価 0118](../../evals/iterations/0118-shipment-drift-and-replay.md)

## 自然文の節に遷移の検査とレビューを結ぶ

要件全体の参照だけ、要件全体の版を持つ、節ごとに式と版を持つ、の三案を発送で比較した。式が成立しても追跡方法の節が式から消える例があり、節の参照があればどこが未検査かを表示できる。モデルの振る舞いが変わった場合は検査結果を失効させ、自然文と式の対応レビューは対象の組で判定する。確認操作のガードを強める修正は、追跡方法の維持を成立させても、配送方法ごとの確認済み状態への到達を失う場合があった。節ごとの形は試作として扱う。[評価 0119](../../evals/iterations/0119-requirement-links.md)

0120 では節ごとの版を idealis-spec 側に置いた。節は Idealis の名前付きの検査を参照し、CLI は現在のモデル判定と対応レビューの版を出す。発送の確認操作を残すために、状態を維持する性質と配送方法ごとの到達を別の検査にした。 [評価 0120](../../evals/iterations/0120-reviewed-clauses.md)

## 同じ値が保たれることを `unchanged` で書く

試作前の判断。発送では追跡方法の保持を `payload(before(status), Shipped) = payload(after(status), Shipped)` と書いている。比較の両辺で同じ射影を繰り返すので、保持の意図を読むには式同士を見比べる必要がある。

| 案                                                     | 判断                                                                     |
| ------------------------------------------------------ | ------------------------------------------------------------------------ |
| 前後の式を等式で残す                                   | 異なる式の比較には引き続き使う。同じ式を二度書く必要がある。             |
| `preserves tracking` のように格納先の名前を取る        | ペイロードや集合の一部分を指定する例で別の宣言が必要になる。             |
| `unchanged(payload(status, Shipped))` を条件として使う | 試作する。既存の二状態の等式へ展開し、他の条件と論理演算で組み合わせる。 |

対象は `transition` の条件。引数では現在状態の式を使い、`before`・`after`・プライムの入れ子は既存の型検査で拒否する。既存の識別子を予約語にしない。比較式の中の `unchanged(...)` は従来どおり値として解釈する。

発送のペイロードと有限集合を例に、同じ IR、TLA+、判定と最短反例深さになることを確認する。整形で元の糖衣を保持する必要はなく、読みやすさの評価は意味の検査と分ける。

**検証結果。** 発送で、繰り返していた等式は66文字から35文字になった。引数全体を `before(...)` と `after(...)` に包んだ明示形と、生成した IR の JSON および TLA+ が一致した。通常の発送では保持が成立し、発送後に Courier に書き換える操作を足すと、元の表記も試作も深さ2で違反した。有限集合の保持は参照評価器と rprob で検査し、名前 `unchanged` の既存の変数と比較式中の variant も維持した。人の読みやすさは未測定。[発送と名前解決のテスト](tests/behavior.rs) · [IR の往復テスト](../idealis-check/tests/ir.rs) · [集合の検査](../rprob/tests/reference.rs)

### 自己モデルでの試用

採用の自己モデルで、現行の版を採用したあとに旧版の結果が届いても、現行の採用を保持する条件を書く。採用が消えた後の状態は既存の `AdoptedIsCurrent` だけでは区別できない。版が同じ遷移で `unchanged(adopted)` を要求し、改版時に採用を解除する条件も別に検査する。正常版と、旧版の受領時に採用を消す版、改版時に採用を残す版を参照評価器と rprob に通す。

**検証結果。** 採用のずれを、同じ版で採用が消える遷移と、改版しても採用が残る遷移として分けた。正常版の両条件は参照評価器・rprob・rtlc で成立した。旧版結果の受領時に採用を消す対照は深さ6、改版時に解除しない対照は深さ5で検出した。前後の等式で書いた版と IR が一致した。採用後の状態だけを見る `AdoptedIsCurrent` は、採用を消す対照でも成立した。[自然言語の規則](../../spec/rmodel-design.md#rmodel-adoption-lifetime) · [故障対照](../rprob/tests/reference.rs) · [IR の照合](../idealis-check/tests/ir.rs)

### 検査結果と測定への適用

検査器比較では、受領した組ごとに結果を固定する。版と検査器の組を量化し、`unchanged(c & r.completed)` と `unchanged(c & r.valueA)` でその組の完了と判定を比較する。別の組の追加は許す。測定では、改善を発行する遷移で `unchanged(confirmed)` を求める。発行と同時に不足分を埋めると、発行後だけを見る不変条件は成立する。その故障と、再受領で判定を上書きする故障、改版で受領記録を消す故障を対照にする。

**検証結果。** 両モデルの正常版で参照評価器・rprob・rtlc が一致した。受領済みの判定を書き換える対照と、改版で受領または完了の記録を消す対照はそれぞれ深さ2。発行と同時に不足する閾値確認を埋める対照は深さ3で検出した。この測定の対照でも発行後を見る3つの不変条件は成立した。量化の内側の式、集合全体の式ともに、前後の等式で書いた版と IR が一致した。[受領結果を保持する規則](../../spec/rmodel-design.md#rmodel-receipt-immutability) · [発行時の条件を保持する規則](../../spec/rmodel-design.md#rmodel-prerequisite-at-publication) · [故障対照](../rprob/tests/reference.rs)

測定の故障を組むとき、`no published (Prerequisite - ThresholdMet) in confirmed` は `published(...)` という呼び出しとして読まれた。括弧から始まる条件の前に `and` を明記する例をチートシートに残した。

## 非同期キューから先頭を取り除く

FIFO キューでは、取り出した一件の後ろに続く列を保つ。既存の `at` と `append` を使って長さごとの分岐を書く案、任意位置を切り出す演算を足す案、`tail(q)` を使う案を比較した。まず FIFO に必要な末尾側の列を返す `tail` を試す。空列では空列を返し、無効な dequeue はガードで表す。既存の `tail` という variant タグはそのモデルで引き続き使える。

同じメッセージを含む列の順序と重複が保たれること、型検査済みの式を IR で往復できること、参照評価器と rtlc が空列を含めて一致することを確認する。実装は Node.js の配列でキューを動かし、FIFO と末尾から取り出す故障を比べる。

**検証結果。** 参照評価器、rtlc、TLC で空列の `tail` と dequeue 時の順序保持が成立した。取り出し後に同じ値が二つ残る例は4手で到達した。IR の `tail` は往復で保たれ、同名の variant として渡した不正な IR は拒否した。実装側で末尾から取り出す故障は、最初の dequeue が来る4手目で検出した。[FIFO のモデル](../../examples/model-patterns/fifo/model.project.json) · [IR の検査](../idealis-check/tests/ir.rs)

最新の検索結果と共有カウンターも同じ仕組みで検査した。検索では二つの完了操作に分けており、一つの公開操作の中で結果を分ける表現が候補になった。共有カウンターの `some worker.loaded` は読み取り済みを示すが、数値演算の型検査はそのガードを使わない。どちらも[台帳](backlog.md)に再現条件を残した。

## 一つの完了操作で更新値を選ぶ

検索の完了を `resolveCurrent` と `resolveStale` に分けると、呼び出し側にも結果の選択が漏れる。ガードで操作を二つに分ける現行案、更新ブロックを分岐させる案、値を `if { 条件 } then 式 else 式` で選ぶ案を比較する。値の条件式を試す。条件と選ばれた式は同じ状態を読み、代入は引き続き同時に反映する。両枝は既存の比較と同じ型互換性を要求し、空集合も枝にできる。

最新の検索結果とキャンセル競合を題材にする。完了操作を一つにし、正常な観測と故障の最短深さが従来のモデルと一致することを確認する。IR の往復、参照評価器と rtlc、有限集合の rprob を照合する。

検索の分割版と一操作版は、最新結果を表示したまま古い要求が残る状態へともに3手で到達した。idealis-check の参照評価器・明示検査に加え、6ステップの SAT でも到達を確認した。Alloy では代入を枝ごとの含意に展開する。枝を選ぶための要素数の比較も、モデルの scope に合わせて整数のビット幅を選ぶ。

## 環境の観測を保存して再検査する

画面履歴、I/O のコールバック順、オブジェクトストアはいずれも、操作の前後で読める値を比較する。再現にはモデルの設定と初期状態、操作列、最初の差までの観測値を使う。同じ観測を別環境で再生し、期待値は毎回 idealis-check から求める。比較対象の投影を接続コードに持たせ、モデルの操作は環境の操作名や画面の URL に依存させない。

まず画面履歴で、型で指定する画面名と環境の URL・DOM 名の対応をアダプターに渡す。直列の操作列を対象に、操作前の観測を含める。食い違いを含む観測は保存して再検査できる。途中で途切れた観測は一致として扱わない。

## 履歴を戻って別の画面へ移る

画面履歴を3エントリの列と現在位置で表す。戻ったあとに新しい画面へ移るときは、現在位置までの履歴に新しい画面を足す。列の内容を位置ごとに展開する代わりに `take(列, 件数)` を試す。件数が0以下なら空、列の長さ以上なら列全体を返す。引数は単一の整数式にする。既存の1引数の variant 名には影響させない。

履歴が指す画面と実際に表示する画面を別々に持つ。ログアウト後に履歴を移動しても、保護画面の URL に対応する表示はログイン案内とする。

参照評価器と rtlc は有限モデル上で、保護画面の表示条件と履歴の接頭辞を保つことについて一致した。TLC 1.8.0 でも両方を検査した。モデルで、履歴を1件早く切る故障は1手、戻る操作の認証漏れは3手で反例になる。Chromium ではログイン・ログアウトを含む操作列の5手目で認証漏れを観測した。通常版では、分岐を替える操作により履歴は3件から2件へ減った。

## ロック順序と進めない状態

二つの worker が同じ二つのロックを取る。取得順だけをモデルの事実で切り替え、操作と検査の式は共有する。完了前の各 worker が次に取りたいロックを持ち、そのいずれも所有済みなら、取得も解放もできない。この条件を一度モデルに書き、全員が完了する状態へも到達できることを確認する。さらに各到達状態の判定を、参照評価器が列挙する実行可能な操作と照合し、停止条件とガードの意味が離れていないか確かめる。

同順では停止は到達不能。逆順では双方が一つずつ取得した2手目に停止へ到達し、別の順序では両方が6手で完了する。参照評価器、rtlc、rprob が一致した。停止の条件を全到達状態で操作の列挙と比較し、完了済みの状態を数えないことを確認した。Chromium などで利用している再生の仕組みで Node.js の worker を駆動し、逆順で両方の取得が相手によって拒否されることを観測した。Alloy の出力は、和の中にある条件式のため、このモデルでは対象外。

逆順の事実で二つの直積を和にすると、TLC のパーサーが単項の `UNION` と二項の `\cup` の優先順位を解決できなかった。二項の和の左辺にある単項の `UNION` を括弧で囲む。TLC 1.8.0 で、同順の停止が到達不能であることと、逆順の停止への2遷移の反例を確認した。

## 状態を持たない式の検査

定数の有限列しか持たないモデルでは、TLA+ に空の変数宣言が出た。初期状態が一つあることを示すため、TLA+ 変換でだけ固定値の変数を持たせる。状態の型検査にも固定値である条件を含めることで、偽の定数式を初期状態の反例として検査する。何もしない操作の有無にかかわらず、成立、初期状態での違反、初期到達を参照評価器と rtlc で照合した。

## 再送が処理を二重に確定させない

要求 ID ごとに確定と応答を分ける。書き込みに成功してから応答を失い、同じ ID が再送されても、保存した確定結果を返す。異なる ID は独立に確定できる。応答を捨てる操作にも「応答を返す」を求めると誤りなので、操作を指定した `transition 名前 on 操作 { ... }` を試す。操作の引数を前後で同じ値に束縛し、ガードを通過して合法な状態へ移った呼び出しを検査する。従来の操作を指定しない形は、すべての操作を検査する。

参照評価器、rtlc、rprob は、再送の規則が正常モデルで成立し、再送時に台帳をもう一度書くモデルは2手目で破れると判定した。TLC 1.8.0 でも同じ反例を確認した。状態を変えない再送にも規則が適用される。idealis-check の操作前検査は、実際に渡された ID で規則を検査する。SQLite の接続試験では、応答消失と別 ID の配送を挟んだ4手目で二重書き込みの差を観測した。

## 確定の前後でプロセスを失う

一つの要求の書き込みを、トランザクション開始、台帳への準備書き込み、確定、応答に分ける。停止と再起動も操作にし、接続を失うと揮発状態だけをリセットする。確定を境に、再起動後の台帳と受領記録は両方空か、両方そろうと期待する。前者からは再処理でき、後者からは保存済みの結果を返す。SQLite では子プロセスが各境界に達したことを通知してから、その子だけを終了する。故障対照では台帳を先に自動コミットする。準備中の値の観測は、接続を開き直した時点の値と区別する。

再起動が取り残されないという時相の問いと、再起動時点の整合性を同じモデルに書く。rprob は時相の問いを含むモデルを既定では拒否する。安全性と到達性の問いだけを検査する明示モードでは、同じ状態と操作を使い、対象外にした時相の問いの名前を返す。進行性は弱公平性ありとなしの両方を明示状態の検査器で比較する。

正常版と故障版を準備書き込みの直後とコミットの直後で強制終了した。正常版では準備書き込みが消え、コミット済みの台帳と受領記録は残った。台帳を先に確定する故障は、準備書き込みの直後に停止させると4手目の再起動で検出した。参照評価器、rtlc、rprob、TLC 1.8.0 でも同じ故障に4遷移で到達した。rtlc と TLC では、弱公平性を課すと再起動が進み、課さないと停止したまま待つ実行が反例になった。

## 待ち続ける worker と公平性の単位

一つのロックを二つの worker が繰り返し取得する。取得操作全体が繰り返し実行されても、同じ worker だけがロックを取れる。ここでは `strong acquire` を従来の操作全体の公平性として残し、`strong acquire(*)` を各引数の組に課す公平性として試す。各 worker に弱公平性を課す版と強公平性を課す版を比べる。FIFO では先頭だけが取得できるので、解放と取得操作全体への弱公平性で個々の要求が進むかを検査する。

rtlc と TLC 1.8.0 では、取り合いのモデルで操作全体への強公平性と各引数への弱公平性がいずれも飢餓を許した。各引数への強公平性、または FIFO と操作全体への弱公平性では、待ち始めた各 worker がいずれ取得する。Node.js の照合では共有メモリ上のロックと待ちチケットを読み、取り合いで Left が繰り返し追い越す有限列と、FIFO でその試行が拒否されて Right が先に取得する列を観測した。

## コミットと外部送信の間で停止する

業務側の確定とアウトボックスへの追加を一つの操作、受信側の確定と送信側の送信済み記録を別の操作にする。停止で送信側の揮発している応答だけを失う。送信前の停止では未送信の ID を回復でき、送信後で送信済み記録の前に止まった場合は同じ ID を送る。受信側の永続的な重複排除で、同じ ID の効果を二重に適用しない。対照ではアウトボックスを作らない版と、受信側が重複を適用する版を試す。HTTP はローカルの受信側へ送る。

停止前後の操作列は、到達性の問いを指定して参照評価器から取り出す。探索順と予算の意味は従来の検査と共通にし、経路が必要な場合だけ親を保存する。構成、初期状態、操作列、最後の状態を生成型の JSON で引き渡せば、停止後の処理を足して同じ実装照合に使える。違反の経路では最終操作まで含める。予算切れは最短経路の確定とは区別する。

送信前と送信後の停止に至る最短列はそれぞれ2手と3手だった。生成した列を SQLite とローカル HTTP の実装に渡した。送信後の停止では同じ ID を2回送っても効果は1回で、効果を重ねる対照は5手目で差が出た。アウトボックスを作らない対照は1手目で差が出た。実装の停止は送信側の DB を閉じて揮発中の応答を捨てる操作で、受信側は動かし続けた。

## 二つのタブが同じ設定を保存する

設定と版はサーバーが持ち、読み込んだ版と最後の応答はタブごとに持つ。保存は読み込んだ版を渡し、一致すれば更新し、不一致なら競合を返す。HTTP の `If-Match` を使い、競合時も再読込して再保存できることを確認する。

タブが読み込んだ版を入れ替えるたびに「このタブの行をすべて除いて新しい行を足す」と書いていた。右辺に現れるキーの行だけを置き換える二項関係の演算 `++` を試す。右辺にないキーは維持する。同じキーに対し右辺が複数の値を持つならすべて残し、状態の多重度は従来どおり検査する。

`++` の優先順位は和・差と同じで、直積が先に結合する。右辺が空でも、左辺から二項関係だと分かれば使える。参照評価器、rtlc、ralloy、rprob で複数値を持つ行と空の右辺を照合した。帰納法の試作も同じ例を Z3 に渡し、別のタブの行を更新する故障を反例として再生できた。Chromium では、古い ETag の保存は4手目で競合になり、再読込後の保存は6手目で成功した。サーバーで条件を外すと4手目で先の更新が失われた。

## キャッシュ再検証の合流と無効化

三つの読み手と二世代のキャッシュを使う。同じ世代を待つ読み手は一つの読み込みを共有する。無効化後の読み手は新しい世代を要求できる。古い読み込みは完了を受け取って待ちを解消するが、値を公開しない。再検証の開始回数、キャッシュ、各読み手に見えた世代をそれぞれ観測する。対照では読み手ごとに再検証を開始する版と、古い完了をキャッシュへ反映する版を試す。

合流しない故障は2手、古い完了でキャッシュを上書きする故障はモデル上の3手で検出した。実行側では新世代を先に公開してから旧世代を完了させる列を使い、後者を6手目で観測した。参照評価器・rprob・TLC 1.8.0 は正常版と故障版で一致した。正常版の状態の問いは、rtlc と9ステップの SAT でも照合した。既存の行置換の例を括弧から始めると `++` が式の続きとして認識されなかった。二項演算子を式の構文と括弧の判別で共用し、後置プライムも式の続きとして扱う。

## バッファが満杯のときに書き込みを取り消す

容量1のバッファと最大2件の待ち行列を分ける。書き込みが受理されるのはバッファに入ったとき。待機中に取り消した要求は待ち行列から外し、先に受理された要求に対する取り消しは結果を変えない。待ち行列から一件だけ外すために `removeAt(列, 添字)` を試す。添字は0始まりで、範囲外なら列をそのまま返す。残りの順序と重複を維持する。

Node.js では待ち行列の先頭と末尾を取り消し、残った要求だけが先着順で届くことを照合した。先に受理された要求を取り消しても配信された。取り消した要求を待ち行列に残す故障は、先頭を取り消す列の5手目、末尾を取り消す列の7手目で検出した。その状態からもう一度読むと、実際に取り消した値が届いた。モデルは3件の書き込み ID を持つ。汎用の位置検索は今回使わず、二つの待機位置から選んだ。

参照評価器・rtlc・TLC 1.8.0 は、正常版で取り消し結果が保持され、待ち行列に残す故障では4手目に取り消し済みの要求が再受理されると判定した。列演算の対照では先頭・中間・末尾、空列、負の添字と長さ以上の添字を確認した。

## ストリームが排出を終える条件

書き込みを待つ列と読み手へ渡した列を分ける。正常終了の要求後は追加の書き込みを受け付けず、先に書き込んだ値を順に排出する。エラーでは待機中の書き込みはエラーで終わり、読み手の次の読み込みもエラーを返す。Node.js の `TransformStream` を読み取り側の high-water mark 0 で検査する。終端と書き込み順を、読み手と書き手の Promise から観測する。

書き込み列と書き込み結果を同じ値の集合として比較するため、`elements(列)` を試す。列に現れる値を集合にし、同じ値の重複は数えない。順序を保つ検査は列のままで行う。

正常終了では2件が FIFO で届いた。変換が終了要求後の値を捨てる故障を4手目に検出した。エラーを通常の終端に変える故障は、書き手にエラーが届いても読み手が EOF を観測した6手目で検出した。両方が待っている状態でのエラーでは二つの書き込みが拒否された。先頭を `append` の引数に直接渡す形は、列が空でないというガードを型検査が使わないため、`read(chunk)` で先頭と等しい引数を取る形にした。実装の観測では読み手に返った実際の値を照合した。

参照評価器・rtlc・TLC 1.8.0 では、正常終了で待機値を保つ性質とエラー時の通知が成立し、待機値を消す故障とエラーを EOF に変える故障はどちらも2手で検出された。

## 要求 ID で順序付きの待ち行列から取り除く

`removeAt` で ID の位置を選ぶ方法は、待ち行列の長さに依存する。`removeAll(列, 除く値の集合)` は指定した値の出現をすべて取り除き、残りの順序と重複を保つ。空の除外集合なら列は変わらない。待機要求は一意な ID を持つため、`removeAll(waiting, item)` でその要求だけを取り除ける。容量1のバッファをあらかじめ埋め、3件の待機要求の先頭・中間・末尾を取り消す。

Node.js の接続試験では、先頭・中間・末尾を取り消したあとに、残りの2件が受付順で届いた。故障版は順に5・7・8手目で取り消し済みの値をバッファに入れ、その後実際に配信した。列演算の対照では複数の除外値、取り除く値の重複、残る値の重複、空列、空の除外集合を確認した。TLA+ では `SelectSeq` を使う。

3件の待ち行列を探索すると、参照評価器・rtlc・TLC 1.8.0 は正常版で取り消し結果が維持されると判定した。待ち行列に残す故障の最短反例は、最初の受理済みの値を読んだ3手目だった。実行試験は3件すべてを待たせてから取り消すため、モデルの最短反例より長い。

## 通知開始後の購読解除と再購読

購読者名のほかに、購読のたびに新しい登録 ID を使う。通知開始時に配信対象の登録 ID を固定する。配信時にその登録が有効なら通知し、終了済みならキューから取り除くだけにする。再購読で同じ購読者に古い通知が移ることを、名前だけで現在のコールバックを探す故障と照合する。登録 ID は有限のモデルでは再利用しない。

参照評価器は、購読解除して再登録した状態へ5手、開始後に別の購読者が登録する状態へ3手で到達した。接続テストではその経路を生成し、Node.js の EventTarget で通知した。古い通知を現在の登録に移す対照は6手目、後から登録した相手を通知に追加する対照は3手目で差が出た。先に通知を受け取ってから解除した場合は、受信済みの記録が残り、他方への通知も届いた。共通の `reachableScenario` で到達経路を接続テストへ渡し、到達不能や探索未完了の場合はシナリオを生成しない。

参照評価器・rprob・TLC 1.8.0 では、現在の登録へ古い通知を移す故障の最短反例は5手、通知開始後の登録を配信対象に足す故障は3手だった。接続テストの再登録の列は別の購読者への配信も確認するため、余分に1手長い。

最初は固定の所有関係を `rel owners` と事実で与えた。rtlc が初期候補の列挙で予算を使い切ったため、同じ分割を `LeftTicket + RightTicket` と購読のガードに移した。このモデルの範囲では所有の組み合わせは変わらず、通常予算で正常版と故障版を検査できた。初期関係の固定値を伝播する最適化は次の検討に残す。

## 事実で固定される関係を初期状態で直接束縛する

`fact { owners = ... }` の右辺が列挙子や sort だけから作れるとき、TLA+ の初期状態ではその値を直接束縛する。事実の中の連言と、等式の左右を入れ替えた形を対象にする。論理和や否定の中の等式は対象にしない。型・多重度と元の事実を引き続き検査するため、矛盾する事実は初期状態を持たない。関係同士が依存する等式は従来の列挙で扱う。

回帰試験では、20組の候補を持つ関係の所有対応を逆向きの等式で指定した。状態1万・仕事100万の同じ予算で、従来の変換は未確定になり、直接束縛する変換は不変条件の成立と1手の到達を返した。論理和で選べる二つの初期値、矛盾する等式、型・Nat の範囲外、別の関係に依存する等式は、参照評価器と同じ判定だった。購読の例は固定の所有関係を使う形に戻し、同じ実行列を再生した。

## 実行環境につなぐパターンの配布単位

画面履歴、I/O バッチ、単一キーのオブジェクトストアを、モデルファイル、標準の操作列、型付きの接続インターフェースを持つ単位として使う。初期状態と操作列を各プロジェクトで書き直すと、モデルの名前や検査範囲がずれる。標準の列は固定し、ルーターの画面対応、コールバックの観測、ストアの接続とキーを利用側から受け取る。モデルの宣言や有限範囲を変える場合は既存の分割モデルと直接接続を使う。今回は DSL の追加構文を設けない。

観測の保存単位はシナリオと、初期状態から最初の観測差までの実測列。観測差は手数、コマンド、期待値、実測値を構造化する。モデルが操作を拒否した場合や環境で例外が発生した場合は、そのエラーをそのまま伝える。正常系と、画面更新漏れ、順序逆転、上書き後の古い版、LIST の欠落を同じ操作列で照合する。

接続試験では、Chromium で戻る操作の画面更新漏れを2手目、Node.js でタイマー相当の処理を誤って microtask にした場合を1手目、ローカル HTTP で上書き後に古い本文を返す場合を2手目、LIST にキーが現れない場合を1手目で検出した。キーが既存なら0手目で停止し、書き込みは0回だった。Chromium の観測記録は JSON を経由し、ブラウザを閉じたあとも同じ差を再現した。S3 実環境での照合は未実施。

観測の再検査では、比較用の関数を環境接続から切り出し、実行時と同じ関数を使う。保存するのは実測値なので、期待値は再検査時にモデルから求められる。Chromium の画面差と S3 アダプターの既存キーを同じ手数・値で再現し、Node.js ではファイル I/O で得た順序の一致と観測の欠落を区別した。[接続と再検査の手順](../../examples/model-patterns/README.md#保存した観測から差を再現する)

## 採番済みアップロードの保存と応答を分ける

二つのアップロードについて、受理、本文の保存と公開先の更新、応答の受け取りを別々の操作にする。受理はサーバーが要求を観測した時点とし、ブラウザは到着確認まで次の操作へ進まない。本文は要求ごとのキーに保存し、公開先と画面表示は別の状態として検査する。保存と画面更新を同じ操作にすると、古い要求の本文は保存できるが公開先は戻さない場合や、保存済みの古い応答だけが遅れる場合が区別できない。対照は公開先の巻き戻りと古い応答の表示を別々に作る。実行側の接続は Chromium とローカル HTTP を使う。

`persist` と `deliver` を別の behavior にし、それぞれで古い要求が更新してはいけない項目を `transition ... on ...` で検査した。behavior で代入しなかった状態は維持される。操作固有の引数は `on persist` で参照できるため、プロパティ側で書き直す必要がなかった。

参照評価器と rprob は、2件のすべての到達状態で両方の規則が成立し、遅延保存と遅延応答の到達経路が4手と5手になると判定した。故障モデルは公開先だけの巻き戻りを3手、画面だけの巻き戻りを4手で検出した。実行試験では、Chromium に新しい結果が出たあとに故障を起こすため、検出はそれぞれ5手目と6手目になる。受理順は操作の前提で、サーバーが受信したことを確認してから次のファイル選択へ進む。要求の通信順序の逆転、複数プロセスでの公開先更新、プロセス停止後の永続性は別のモデルが必要になる。

## 選択順とネットワークの到着順を分ける

ブラウザでの選択を `choose`、サーバーでの受理を `accept` に分ける。ブラウザは選択順の番号を送る。サーバーが認識する最新の選択は、受理済みの番号のうち最大のものとする。画面側はブラウザで選択した番号を使う。モデルでは番号の値を持ち回らず、二つの要求の選択順を固定関係 `newer` で表す。対照は、到着するたびに無条件で最新の要求を書き換えるサーバー。新しい到着や応答を待たせる操作はブラウザのネットワーク境界に置き、サーバーの受理を待ってから次のモデル操作へ進む。

括弧で始まる次の条件は、直前の名前に続く呼び出しとして読まれることがある。条件ブロックの区切りに任意のカンマを使えるようにする。カンマはブロック直下で条件が一つ読み終わった位置だけで消費し、括弧内の関数引数と区別する。量化の直後でも次の条件のスコープを明示できる。既存の並記と明示的な連言は引き続き使える。

参照評価器と rprob で2件のモデルを検査した。正常版の公開・表示・受理の規則は成立した。到着順の故障モデルでは最新受理の規則が4手、公開先の規則が5手で破れた。Chromium で新しい表示が出てから古い HTTP 要求を通すと、同じ故障による古い本文の公開が7手目に観測できた。新しい選択の番号がまだサーバーに届いていない間は、サーバーがその選択を先読みできない。番号の比較は一つのブラウザセッションと一つのサーバーを前提にしている。

カンマの回帰試験は、明示的な連言と同じ判定を返し、先頭や連続したカンマを拒否した。アップロードの `ServerKnowsNewestAccepted` で、括弧で始まる含意を前の条件から区切るために使った。

## 在庫引当に失敗した決済を補償する

注文の進行状態と、決済サービスで確定した返金件数を別の状態にする。在庫引当が成功した注文は完了し、失敗した注文だけを返金に進める。返金の確定、応答消失、応答確認を別の操作とする。ローカルの決済サービスは返金台帳を SQLite に書き、試験が指示するまで HTTP 応答を保留する。再送では同じキーを使う。注文は応答を確認してから取り消しを確定する。

返金要求が再び送れても、応答を永久に失い続ければ注文は確定しない。応答待ちの状態が繰り返し現れるときに一度は応答を確認する仮定を `strong confirmRefund` で置く。弱公平性だけの場合は応答を毎回失う反例を探す。

ローカル HTTP の接続試験で、引当成功時の返金要求は0回、引当失敗後に HTTP 接続を切ったケースでは要求2回・返金1件だった。重複確認を省く故障は5手目、応答の消失を確認とみなす故障は4手目で検出した。SQLite はメモリ上で動かしたため、確認したのは応答消失後も決済サービスの確定記録が残る挙動。接続試験の範囲は、一つの稼働中の決済サービスに対する直列の要求。

参照評価器と rprob の安全性検査は同じ手数で両方の故障を検出した。idealis-check の明示探索では強公平性の仮定で進行性が成立し、弱公平性に置き換えると返金と応答消失を繰り返す循環が出た。有限の試験は `idealis-check witness` が返す経路を使う。時相の反例は別の形式で返るため、循環部分をそのまま試験操作として再生する方法は追加の検討に残す。

## 時相反例をモデルのコマンドに戻す

`idealis-check witness` の時相版は、反例の初期構成、初期状態、操作列、循環へ戻る位置を返す。最後の操作で循環の入口に戻る。モデル上の停止ステップは `null` として位置を残す。明示検査器から受け取った各前後状態と操作名を、参照評価器で進めた結果と照合する。操作の引数が同じ前後状態から一意に決まらない場合はエラーにする。公平性は操作の引数で区別することがあるため、候補を推測して補わない。

ロックの取り合いでは、左と右の引数を復元し、循環の最後が入口に戻ることを参照評価器で確認した。値型を持つ状態と二項の固定関係、停止だけの循環、探索予算切れも試した。引数が違っても同じ前後状態になる操作は復元を拒否した。返金では変換した反例を HTTP で3周再生し、台帳1件と返金待ちの注文を観測した。実行試験はその有限回の観測、時相の判定は明示検査器の結果として扱う。

## 反例の辺に検査器が選んだ引数を残す

時相反例を生成する検査では、有限の引数の組ごとに名前を持つ遷移へ展開する。引数を状態変数に追加すると停止と公平性の意味が変わるため、状態と公平性の式は従来のままにする。遷移名と引数の表からコマンドを作り、参照評価器でその引数に対応する前後状態を照合する。通常の検査は従来の量化された遷移を探索する。

同じ状態を作る二つの引数のどちらかを前後状態から推測していた箇所を、遷移名からの復元に置き換えた。特定の引数が止まり続ける worker のモデルで弱公平性の反例と強公平性での成立を確認した。構造化した引数では数値と有限列を入れたレコードを再現した。反例生成用の展開には、明示検査器の4096枝から生成する停止用の枝を除いた4,093組の上限がある。

TLC 1.8.0 でも worker の通常変換と引数ごとの変換を比較した。弱公平性では両方が違反、強公平性では両方が成立し、それぞれの探索で到達した状態は8個だった。

## 共有メモリの CAS と世代の一周

値と世代を `record Word` にまとめ、CAS が比較する一つの単位にする。世代が再利用されたかを検査できるよう、実際の更新回数は別に保持する。書き手は最大2回更新し、読み手は一度の読取りと一度の CAS を行う。モデル検査で A→B→A までの操作列を作り、Node.js の二つの worker で再生する。値だけを比較する場合と、1ビットの世代が一周する場合を対照にする。実装側は値と世代を一つの共有整数に詰める。

CAS のモデルでは五つの初期値がすべて決まっていても、明示検査器はレコードを含む候補の列挙で予算を使い切った。固定の `fact` と同じ方法で、`init` の無条件の等式と空集合条件から状態変数を直接束縛する。元の条件と値のドメイン検査は残す。論理和・否定・含意の内側は従来どおり評価する。

実行試験では4種類の世代を使うと新しい読み取りの CAS が通り、A→B→A をまたぐ CAS は失敗した。値だけの版と一周する版では4手目に古い CAS が通った。参照評価器と明示検査器も、正常版の性質が成立し、二つの対照が4手で違反することに一致した。明示検査器は初期化の変更前に仕事40万の予算を使い切り、変更後は同じ予算で判定できた。初期値の論理和、相反する等式、多重度で許されない空集合、Nat の範囲外も照合した。

TLC 1.8.0 の実行でも、正常版は15状態を探索して成立し、値だけの版と世代が一周する版は両方とも4手目で違反した。

既存の TLC・Alloy オラクル20件を再生成し、全件の判定が以前と一致したことを確認した。別の既存モデルも、初期束縛後は従来の小さい予算で深さ2の違反まで到達する。予算切れの対照は、状態予算を1にすると引き続き未確定になる。

## 一つの条件で複数の状態を更新する

CAS の成功条件は、共有値の更新と結果の確定に共通する。`update` の中で `if { 条件 } then { 更新群 } else { 更新群 }` と書き、両方の更新を同じ条件で選べるようにする。`else` は省略できる。その枝で代入しない変数には遷移前の値を使う。両枝で同じ変数を代入でき、同じ枝の中や同じ更新ブロックでの重複はエラーにする。条件と右辺は既存の同時更新と同じ状態で評価する。構文の段階で各変数の条件付き値へ展開し、検査器や IR は既存の形式を使う。

CAS は比較条件を2か所から1か所、タブ設定の保存は版の比較を4か所から1か所にまとめた。変換後の TLA+ と Alloy を個別代入のモデルと比較し、参照評価器の結果も照合した。負荷の対照では、展開した式の数も既存の解析上限に数える。重複代入や両枝とも空の条件付き更新は拒否する。

まとまった更新を使う両モデルを TLC 1.8.0 に渡した。CAS は15状態、タブ設定は493状態を探索し、古い書き込みを拒否する性質は両方で成立した。Node.js worker と Chromium を含む接続テストも、同じ故障対照を検出した。

## 複数の通知が同じ購読を参照する

通知ごとに発行した時点の登録を保留する。発行時の組、未配信の組、配信した組、解除により捨てた組を、それぞれ `Notice -> set Registration` で表す。再登録は同じ購読名を使い、新しい登録 ID を割り当てる。通知名だけが違う二つの仕事を別として扱い、古い登録を捕まえた通知は再登録後にも古い登録へ照合する。対照は、現在の登録へ付け替える故障と、同じ登録を宛先に持つ仕事を一緒にキューから消す故障。

通知IDと登録IDを組にしたモデルでは、明示検査器で性質を判定できても、参照評価器の経路生成は、空で始まる四つの二項関係の初期候補を掛け合わせて予算を使い切った。経路を生成するときも、TLA+ 変換が使う無条件の初期制約を使う。固定値は既存の型と多重度を満たす候補に絞り、残った候補について事実と初期条件を再評価する。参照評価器と rprob の通常の予算比較は、従来の候補数で行う。

明示検査器と経路生成は、付け替えの故障を最短5手、まとめ消しの故障を4手で検出した。実行試験では、付け替えの前に通知を2件発行するため6手になる。正常版では、登録の解除前なら2件とも届き、解除をまたいで発行すると新しい通知だけが届いた。通知 ID は2種類、登録 ID は2種類で、それぞれ一度使う範囲を検査した。

固定の初期値で候補を絞ると、参照評価器は状態予算2万で再登録への5手の経路を生成した。固定条件に加えて論理和で残る二つの合法な初期状態と、予算切れで経路の完全性が確かめられないケースも確認した。

TLC 1.8.0 では正常版の配信先の性質が248状態の探索で成立した。付け替え版は配信先の規則、まとめ消し版は発行した組を追跡する不変条件に違反した。

## 再利用した通知 ID と遅れて届く配信確認

配信確認は通知 ID と発行世代の組を指す。発行元は、同じ組が現在も保留中の場合だけ、保留の削除と確認済み記録を同時に進める。最初の世代を確認してから次の世代を発行し、以前の確認が再送される場合を残す。Node.js の MessageChannel で確認を運び、SQLite の削除条件から ID または世代を外す対照を作る。

明示検査器と参照評価器の経路生成は、世代を無視する故障を5手、通知 ID を無視する故障を4手で検出した。生成した経路を MessageChannel とメモリ上の SQLite で再生しても同じ手で差が出た。正常版は古い確認を受けても新しい世代を保留し、新しい世代への確認で処理を完了した。同世代の別 ID は保留に残った。

検査の範囲は通知 ID 2種類と、それぞれの発行世代2種類。以前の送達から確認を再送できるようにするため、モデル上の送達履歴は残している。実行試験のトランザクションは一つの SQLite 接続で順に実行する。

TLC 1.8.0 では、正常版の古い確認に関する規則が89状態の探索で成立した。世代を外した版と ID を外した版は、それぞれ対応する遷移規則に違反した。

## 条件の更新と待機登録の競合

待機側の条件確認、待機登録、書き手の状態更新、通知を別々の操作にする。待機前にすでに条件が成立した場合は、待機登録時の再確認で先へ進む。条件が偽のまま通知された場合は、もう一度条件を確認する。Node.js では `Atomics.waitAsync` の戻り値で登録の有無を観測し、試験は待機登録の応答を待ってから次の操作を送る。時間差を作るための待ち時間は使わない。

通知が登録より早いと、worker を起こした件数は0だった。正常版は共有値の比較で待機を省き、故障版は4手目で待機に登録された。条件が偽のまま起床した場合は、正常版が再確認へ戻り、確認を省く故障版は3手目で先に進んだ。接続試験の範囲は1つの待機 worker と1つの更新側。

明示検査器では、条件確認・待機登録・消費の弱公平性の下で、通知後に処理が完了した。早い通知を取りこぼす版では待機状態に到達し、停止だけを繰り返す反例が出た。`repeatedTemporalScenario` に0を渡すと循環の入口までを切り出せるため、故障版の反例を正常モデルの期待値に照合し、実際の worker が停止地点に入ることを検出した。

TLC 1.8.0 でも、正常版は12状態を探索して通知後の完了を確認できた。早い通知を取りこぼす版は時相の規則に、起床後に条件を読み直さない版は準備完了に関する不変条件に違反した。

## 同じ待機列で別々の条件を待つ

待機登録は順番を持つため、2つの worker を有限列に置く。状態更新で条件が成立するのは片方だけ。全員への通知は、その時点の待機者を起床済みに移す。各 worker は自分の条件を読み直してから処理を完了する。対照の通知は先頭1件だけを起こす。登録完了の応答で順番を制御し、起床の応答は実際の `Atomics.waitAsync` から取る。

Node.js の2つの worker を左、右の順に待機させ、右の条件だけを成立させた。一度に1件へ通知する版では4手目に左だけが起き、追加の通知で右が起きた。2件へ通知する版では両方が起き、右だけが処理を完了した。明示検査器と参照評価器でも、1件版が4手目で条件を満たした待機者を取り残すと判定した。明示検査器では、起床済みの各 worker が進むという弱公平性の下でも、1件版には条件を満たした worker が待機に残る循環があった。モデルの範囲は待機者2つ、条件の成立1回、通知1回。

TLC 1.8.0 でも両版をそれぞれ17状態まで探索し、全員への通知では完了の性質が成立し、先頭1件への通知では違反した。

## 資源を予約してから受領するまでの取り消し

資源が空いているときだけ、待機中の要求へ予約を作る。受領するまで取り消しが可能で、取り消す場合はその要求の予約を解放する。受領後に来たタイムアウトは所有を変えない。予約・所有の状態と、実際に資源を占有している要求を別々に観測する。

接続試験では、AbortController でタイムアウトを発火して受領との順を固定した。予約が残る故障を2手目、別の要求にも予約を出す故障を4手目で検出した。明示検査器と参照評価器は、両故障に2手の最短反例を返した。接続試験の二重予約は最初の要求の受領とタイムアウトまで経由する。検査範囲は一つの資源と二つの一回限りの要求。

## 期限切れ後に再貸出した資源を古い操作から守る

同じ借り手に再貸出できるようにし、貸出ごとの世代で返却と書き込みを照合する。新しい貸出を有効にするトランザクションで、書き込み先が受け付ける最小世代も引き上げる。世代の更新を新しい借り手の最初の書き込みまで遅らせる場合を対照にする。期限切れは試験から指示する。

世代の順は固定関係 `newer` で宣言した。rprob と参照評価器で正常版の規則が成立し、二つの故障には4手の最短反例が出た。SQLite の接続試験では、古い返却を試す手を加えたあとで古い書き込みを送るため、検出は4手目と5手目。正常版では新しい貸出が維持され、新しい世代のデータだけが残った。

検査の範囲は一つの資源、同じ借り手の二つの貸出世代、貸出と保存先の境界を一つのトランザクションにまとめた場合。期限切れは試験から送った操作であり、実時間による順序は扱っていない。

TLC 1.8.0 では、正常版の書き込みの規則が59状態の探索で成立した。返却と書き込みの故障はそれぞれ対応する遷移規則に違反した。

## 貸出管理と書き込み先を別々に確定する

貸出管理側は新しい世代を準備済みとして保存する。書き込み先では、その世代を受け入れの下限として別に保存する。貸出管理側は下限を確認してから貸出を有効にする。停止で失うのは確認の記憶。準備と書き込み先の下限は独立に残る。二つの SQLite ファイルを使い、貸出管理側の接続を閉じて開き直す。対照は、再開時に保存された準備をそのまま有効な貸出として公開する方式。

rprob と参照評価器は正常版で公開と書き込みの規則が成立すると判定した。準備済みの貸出を早く公開する故障では3手目に公開の規則が破れ、4手目に古い保存値が書き込まれた。SQLite の接続試験でも先に公開の差を記録し、その状態へ実際に古い書き込みを送って保存値を確認した。正常版では登録前なら再開後の登録1回、登録後なら同じ世代への登録2回を観測し、いずれも新しい世代の書き込みだけを受け入れた。停止の再現は接続の閉じ直しで、範囲は2つの SQLite ファイルと1回の貸出世代更新。

TLC 1.8.0 でも、正常版の公開と書き込みの規則は成立した。故障版は両方の規則に違反した。

## 保存先の切り替えで貸出世代も移す

旧保存先を閉じてから本文と書き込み世代の下限を複製し、そのあとに新保存先を公開する。旧保存先をキャッシュしている書き手と、古い世代で新保存先に書く書き手を別に扱う。二つの SQLite 保存先を用意し、本文だけの複製と、旧保存先の閉鎖を無視する実装を対照にする。

明示検査器と参照評価器は、下限を移さない故障を公開の3手目と古い書き込みの4手目、旧保存先を開く故障を4手目で検出した。SQLite の試験は双方の保存先を順に試すので、書き込みとして観測した差は4手目と5手目だった。正常版は旧本文を維持し、新保存先に現在の世代で書いた本文だけを反映した。検査範囲は保存先2つ、2世代、切り替え1回。10 atom のため rprob の二項関係の対応上限を超えた。

TLC 1.8.0 でも、正常版は20状態の探索で古い書き込みを拒否する性質が成立した。下限の移し忘れと旧保存先を開く故障は、それぞれ対応する遷移規則に違反した。

## 差分の再送と保存先切り替え

初期値0を取得済みとして開始し、旧保存先の書き込みを連番付きの差分として保存する。新保存先は次の連番だけを適用し、データと適用済み位置を同時に記録する。複製側の接続を閉じている間にも旧保存先へ書ける。旧保存先を閉じたあと、最終位置まで適用した時だけ読み取り先を切り替える。対照は、適用済み差分を再度加算する方式と、追いつく前に切り替える方式。

停止中に新しい書き込みがあったことを履歴に記録し、操作列の生成時にその記録を条件にした。停止している状態を条件にするだけだと、停止前に全件を書ける経路が選ばれた。明示検査器と参照評価器では、二重反映と早すぎる切り替えをそれぞれ3手で検出した。二つの SQLite ファイルを使う照合では、複製側の接続を閉じる順序を固定し、再送の6手目と切り替えの8手目で検出した。正常版の最終位置と読み取り値はともに2。

## S3 のクライアントを接続する

単一キーのモデルは、成功した書き込みのあとに本文と一覧が一致するかを扱う。AWS SDK の応答形式、ページ送り、認証は環境側の境界に置く。クライアントとバケットは利用側から受け取り、SDK を使う場合もモデルと再生側の依存関係は共通にする。GET の `NoSuchKey` を未存在とし、権限や通信の失敗は照合を中断する。LIST の2ページ目に既存キーがある場合は、開始時の照合で書き込みを止める。

ローカル試験では、正常系4観測の一致、2ページ目にあるキーによる開始時の停止、アクセス拒否と継続トークン欠落の伝播を確認した。SDK v3.1178.0 の集合クライアントをアダプターに直接渡す例を型検査した。同じ SDK をローカル HTTP の S3 形式の応答につなぎ、4観測の一致と2回の次ページ取得を確認した。

## 圧縮された差分ログからの再開

削除済みの最後の位置を境界とし、複製側の位置が境界より古いときは差分を適用せず、スナップショットを要求する。複製側の位置が境界と同じなら、次の差分は読める。スナップショットの採取と適用は別の操作にする。採取位置とデータは同じ読み取りで取得し、適用時にはその対を保存する。採取後の追記や追加の圧縮は別操作で再現する。対照は、欠落を通知せず再開を待ち続ける方式と、採取時のデータに適用時の最新位置を付ける方式。

連番と本文の相違を観測できるよう、1差分で連番を1、集計値を2進める。明示検査器と参照評価器では正常版の3条件が成立し、欠落の見逃しは3手、境界の等号の誤りは2手、最新位置へのすり替えは6手の最短反例になった。SQLite では初期欠落の操作列をモデルから生成した。採取後の追記は差分で回復し、その差分も削除される場合は2回目の欠落を通知して再取得する。正常版はどちらも位置3、集計値6に到達した。対象は単一の複製、最大3差分、同時に採取するスナップショット1件。

TLC 1.8.0 でも、正常版の不変条件は90状態、二つの遷移条件はそれぞれ180状態の探索で成立し、3つの故障が対応する条件に違反した。rprob はこのモデルの整数値を有限 atom の対応範囲外として返した。

## 再同期の要求世代と採取位置

再同期をやり直すと、古い要求の応答が新しい要求の応答より後に届くことがある。要求の世代はどの応答を受け入れるかを決め、採取位置は公開済みの複製が後退しないことを保証する。古い要求でもサーバーでの採取が遅れれば位置は新しくなる。現在の要求でも、採取後に差分適用が進めば位置は古くなる。二つの条件を別々に取り除き、それぞれ独立に検出する。HTTP の到着、採取、配信を試験側で制御し、時間待ちで順序を作らない。

古い要求が位置2を返しても新しい要求で公開した位置1を維持し、後続の差分で位置2へ進む。現在の要求が位置1を返しても、差分で進んだ位置2を維持する。HTTP の照合は両方とも8手目で故障を見つけた。明示検査器と参照評価器では、世代を確認しない故障に4手、位置を確認しない故障に5手の最短反例が出た。範囲は同じ原本への二要求、差分2件。

モデル内では `deliver(epoch, position)` の数値引数を `epoch.captured` と等しい場合に限定した。存在ガードのあとに `epoch.captured >= cursor` を直接書く試作は、単一の整数が必要という型エラーになる。HTTP の試験はモデルの引数から値を作らず、サーバーで採取された位置を受信する。

TLC 1.8.0 では正常版の両方の遷移条件がそれぞれ214状態の探索で成立し、各故障は対応する条件に違反した。

## 存在ガードから単一値を確定する

状態を更新する前に `some` で存在を確認できるなら、既に高々一つと分かる式に限り後続のガードと更新で一値として使う。条件付きの値では成立側に限って同じ根拠を渡す。連言は書いた順に成立を確認する。選言の一方や否定の中で確認した存在は外に出さない。原本と更新後の状態が入れ替わる式へ根拠を持ち越さない。構文と IR は維持し、再同期の採取位置を照合用の引数から外せるか確かめる。

再同期を `deliver(epoch)` に変更した。操作の有効性を決める `some epoch.captured` を先に評価し、採取位置の比較と数値更新は状態から直接読む。列の先頭は `some at(pending, 0)` で同様に扱う。未確認、別キー、複数行、条件が偽の枝は単一値に絞らない。TLA+ lowering は存在を確認するガードを持つ操作で、更新式より先にガードを評価する。

IR の往復後も同じ判定を返した。再同期の二つの遷移条件は TLC 1.8.0 でそれぞれ214状態を探索して成立し、古い応答を受け取る直前の状態にも到達した。世代確認または位置確認を外した対照も引き続き対応する条件に違反した。通常の連言全般への絞り込みや、列の長さからの推論はこの試作の対象外。

## 原本の世代をまたぐ再同期

要求 ID は応答が現在の要求に属するかを判定する。原本の世代は連番と本文を解釈する範囲を定める。切り替え直後は以前のスナップショットを保持しても読み取りに公開しない。現在の要求に対して現在の原本が返した最初のスナップショットは、その連番が以前の原本より小さくても受け入れる。数値による後退の確認は同じ原本の中で行う。実装との照合では二つのローカル HTTP エンドポイントを用い、現在の要求が古い接続先に届いてしまう対照と、原本をまたいで連番を比較する対照を検出する。

レコードを二つの要求に結び付ける受信箱は36タプルの領域を持つため、参照評価器は初期候補を列挙できず、操作列の生成が未確定になった。初期状態が閉じた式で固定されている場合は値を直接束縛し、領域・多重度・残りの初期条件を検査する。固定がなければ従来どおり列挙上限を使う。必ず値を一つ持つ受信箱を空に固定した対照は `empty` になる。

正常版は新しい原本の位置1を受け入れ、差分の応答で位置2を公開した。現在の要求に古い原本から位置2が届いても公開値を保った。明示検査器と参照評価器の最短反例は、原本をまたいで位置を比較する故障が4手、原本を確認しない故障が7手。HTTP では前者を4手目、後者を同じ位置の別の本文が揃った8手目で検出した。範囲は切り替え1回、原本2つ、要求2件。

TLC 1.8.0 ではそれぞれ58状態の探索で正常版の遷移条件が成立し、二つの故障は対応する条件に違反した。

## 同じ原本名の再利用と遅延した応答

原本の識別子を接続先の名前とその実行世代の組にする。A→B→A と戻る場合、前回の A と今回の A は同じ URL を使う。保留中の応答には採取時の識別子を持たせ、公開と読み取りの両方で現在の組と比較する。対照では、それぞれの比較を接続先名だけにする。HTTP では同じ A のサーバーが世代を更新し、前の世代で採取した応答は更新後に送る。

正常版は旧世代の保存値を隠し、遅延した応答を受け取っても保存値を変えなかった。同じ URL へ再度リクエストすると、新世代の同じ連番で新しい本文を公開した。接続先名だけで読む故障と公開する故障の最短反例は、明示検査器と参照評価器でそれぞれ3手と4手。HTTP では同じ操作列で順に両方を試すため、4手目と5手目で検出した。範囲は二つの接続先、A の実行世代2つ、同時に保留する応答1件。

TLC 1.8.0 では正常版の各条件が146状態の探索で成立し、二つの故障は対応する条件に違反した。読み取りと公開は同じ識別子の等値を使う。現状はそれぞれの操作に条件を書くため、共有の規則を一箇所で宣言できる構文の検討材料にする。

## オフライン編集の3者マージ

各編集者が読み取った基準版、現行版、提出された全文書を別に持つ。未編集の項目には現行値を残す。双方が同じ値を選んだ更新も受け入れる。双方が同じ項目を別々の値に変更した場合は文書全体の変更を拒否する。対照は、提出された全文で置き換える方式、競合する更新を受け入れる方式、競合を検出するまでの一部の更新を残す方式。実装側では SQLite に文書と基準版を保持し、モデルと別の項目走査でマージする。

ドッグフードの照合は各手で検証器を起動する。検証器は基準版が空に固定されていても、18タプルの部分集合を毎回作っていた。検証器の初期化にも既存の固定値の束縛を使う。同じモデルと競合を起こす操作列を含む JSON に対して、変更前後のデバッグビルドの `idealis-check validate` の出力を比較する。計測はビルドを除き、Hyperfine でウォームアップ3回、各12回の実行時間を比較する。

SQLite の照合では、変更が別項目にある場合と同じ値を選んだ場合に、現行のタイトルと編集したラベルを両方保存した。同じ項目を異なる値に変更した場合は競合を返し、文書を保った。三つの故障はいずれも4手目で検出した。明示検査器と参照評価器の最短反例も4手。TLC 1.8.0 では正常版の4条件をそれぞれ225状態で確認し、各故障は対応する条件に違反した。範囲は編集者2人、2項目、編集者ごとに1回の提出。

Apple M5 の arm64 環境で、前後のデバッグ版 `idealis-check validate` が同じ JSON を返すことを確認した。Hyperfine 2.0.0 による平均実行時間は変更前158.3 ± 5.1 ms、変更後1.9 ± 0.1 ms。この値は当該モデルの1回の検証コマンドについての計測。

## オフライン編集の応答消失と再送

要求 ID に提出内容と確定した応答を結び付ける。同じ ID と本文なら、現行版が進んでも以前の応答を返し、履歴を増やさない。同じ ID で異なる本文が届いた場合は拒否し、最初の記録を保つ。編集と結果の記録を同じ SQLite トランザクションで確定し、応答が消失する操作ではその後に HTTP 接続を切って SQLite を開き直す。対照は再送時の再判定、同じ編集の二重記録、異なる本文への既存応答の流用。

HTTP と SQLite の照合では、成功した要求が後から競合に見える場合と、最初の競合が後から成功に見える場合の両方で、最初の判定と版が返った。同じ本文の再送は版を増やさず、同じ ID の異なる本文は拒否した。再判定と異なる本文への応答流用は6手目、二重記録は3手目で検出した。参照評価器の最短反例はそれぞれ5手、3手、3手。モデルは編集項目1つ、要求 ID 2つ、保留中の応答1つまでを扱う。

TLC 1.8.0 は正常版の各条件を5,977状態で確認し、3つの故障が対応する条件に違反した。idealis-check の明示検査器は既定予算で正常版の履歴条件を `unknown`（`bounded`）とした。回帰試験は参照評価器で反例を確かめ、TLC での照合を追加の根拠とする。同じ応答の式を受領記録と配信待ちに書くため、この例を更新内の中間値を共有する構文の検討にも使う。

## 再送記録の削除と受付期限

受付可能な最も古い発行世代を保存し、発行世代がそれより小さいときだけ拒否する。削除処理は拒否対象になった世代だけを消す。境界と等しい世代は再送可能なので記録を保つ。発行世代はサーバーが発行した識別子の一部として扱い、同じローカル ID を次の世代で新規発行できる。試験は論理世代を進め、削除後に SQLite を開き直す。対照では拒否を省くか、境界と等しい世代まで削除する。

発行時刻は発行元が決めた論理世代。試験では同じローカル ID を持つ二世代の正規の識別子を用い、受付下限は永続化する。削除は指定世代に対して実行する。正常版は旧世代の記録が SQLite から消えたあとも旧要求を拒否し、新世代を新しい要求として受け付けた。境界での再送は同じ版を返した。旧世代を受け入れる故障と境界を削除する故障は、明示検査器と参照評価器の最短反例がいずれも2手。SQLite では両方とも再接続後の5手目で二重更新を検出した。

TLC 1.8.0 では、正常版の3条件がそれぞれ54状態の探索で成立し、二つの故障は対応する条件に違反した。

## 一部が確定した同期バッチの再送

固定のバッチに独立して確定できる二つの項目を入れる。項目の履歴と受領記録は SQLite の同じトランザクションで確定する。HTTP 接続の消失は項目の確定を取り消さない。再送は確定済み項目を読み飛ばし、未確定項目の再処理を許す。バッチの応答は確定項目を列挙し、全項目が揃った場合だけ完了を返す。対照は確定済みの二重適用、項目の記録をバッチ全体の記録と見なす方式、一部の確定を完了として返す方式。

正常版は固定バッチを再送しても最初の項目を二重確定せず、途中で `Partial` と確定項目1件、残りの確定後に `Complete` と2件を返した。接続試験で二重適用は5手目、早い完了通知は6手目、未確定項目を飛ばす故障は9手目で検出した。明示検査器と参照評価器の最短反例は順に3手、3手、5手。範囲は一つのバッチ、二項目、HTTP 接続を同時に一つだけ処理する場合。

TLC 1.8.0 では、正常版の4条件がそれぞれ36状態の探索で成立し、三つの故障は対応する条件に違反した。

## HTTP サーバーの受付停止とドレイン

受付を閉じる操作、受け付けた応答の完了、サーバー自体の停止を分ける。受付後の要求はドレイン中でも完了できる。ドレイン中の新規要求には拒否応答を返し、未完了の要求がある間は停止の試行を見送る。対照は、受付停止後に新規要求を受理する方式と、処理中の接続を閉じて停止する方式。モデルの時相条件では応答を完了する処理と停止を試行する処理の公平性を明示する。実装との照合はローカル HTTP の応答を試験で保留し、時計で処理順を決めない。

ローカル HTTP では、受付を閉じたあとの要求に503を返し、保留していた要求には本文を届けてから停止した。受付を続ける故障は3手目、保留中に接続を切る故障は4手目に検出し、明示検査器と参照評価器の最短反例はそれぞれ2手と3手。明示検査器では完了と停止が弱公平ならドレインから停止に至る。完了の公平性を外した反例を3周再生すると、停止を試しても受理済みの要求が保留のままだった。実装試験は有限の操作列であり、稼働中のスケジューラが公平であるという検証は含まない。範囲は HTTP サーバー1つ、要求2件、受付停止1回。

TLC 1.8.0 でも、正常版の時相条件は34状態の探索で成立した。完了の公平性を外すと同じ条件に違反した。受付と停止の遷移条件は正常版でそれぞれ51状態を探索し、二つの故障で対応する条件に違反した。

## ドレイン期限と競合する応答完了

期限到達と打ち切りのコールバックを分ける。同じ期限で完了と打ち切りのどちらが先に実行されても、最初の結果を記録し、接続と処理資源を一度だけ解放する。期限より前の打ち切りは保留中の応答を残す。期限への到達、打ち切り、停止の各処理を弱公平とした場合の停止も検査する。HTTP 照合では論理時刻を進め、二つのコールバックを外から指定した順で実行する。

同じ論理期限で完了を先に送ると HTTP 本文を受信し、打ち切りを先に送ると接続切断を受け取った。どちらも後続のコールバックは結果と解放回数を保つ。早すぎる打ち切りは接続試験の3手目、両方向の上書きは6手目で検出した。明示検査器と参照評価器の最短反例はそれぞれ3手と5手。期限への到達も弱公平とした明示検査器では停止の時相条件が成立し、その公平性を外すとドレインに留まる反例が出た。試験範囲は受理済み HTTP 要求1件、論理期限1回。

TLC 1.8.0 では正常版の遷移条件は30状態、不変条件と時相条件は15状態の探索で成立した。期限前の打ち切りと両方向の上書きは対応する遷移条件に違反し、期限処理の公平性を外すと時相条件に違反した。

## HTTP ストリームを確認済み位置から再開する

サーバーの送信位置、クライアントが読み取った未確定イベント、確定済み位置を分ける。再接続には確定済み位置を使う。切断中は送信済みや受信済みでも未確定のイベントを失う。境界のイベントが再送されても二重適用しない。接続試験は NDJSON の HTTP ストリームを明示的に切断し、クライアントの SQLite を開き直す。対照は送信済み位置から再開する方式と、境界をもう一度適用する方式。

モデルから、イベント2が送信済みだが未読の経路と、受信済みだが未確定の経路を生成した。正常版はどちらも位置1から再接続し、イベント2を一度だけ処理した。送信済み位置から再開する故障では先にイベント3が届いた。境界の再送を再度確定する故障では、位置1のまま処理件数が2になった。明示検査器と参照評価器の最短反例はそれぞれ4手と7手。範囲は3イベント、1本の接続、未確定のイベント1件まで。

TLC 1.8.0 では正常版の遷移条件はそれぞれ46状態、不変条件は23状態の探索で成立し、二つの故障が対応する条件に違反した。

## EventSource の自動再接続とアプリの確定位置

EventSource は再接続時に最後のイベント ID を送る。アプリがそのイベントの処理を確定するのは別の操作とする。サーバーは受信したヘッダーを観測し、アプリの確定済み位置を使って配信を再開する。対照は、ヘッダーを確定済み位置と見なす方式。Chromium のネイティブな自動再接続を使い、アプリは処理の確定を別の HTTP 要求で SQLite に保存する。試験では確定できる時点を操作列で制御する。[HTML Standard の Last-Event-ID](https://html.spec.whatwg.org/multipage/server-sent-events.html#the-last-event-id-header)

Chromium はイベント2の受信後、アプリの確定位置が1のまま `Last-Event-ID: 2` で再接続した。正常版はイベント2を再送し、アプリの確定位置も2に進んだ。ヘッダーを確定位置として扱う故障はイベント3を先に送り、接続試験の7手目に検出した。明示検査器と参照評価器では再開位置の差が最短4手、次のイベントの欠落が最短5手。範囲は Chromium の購読1つ、イベント3件、未確定の処理1件まで。

TLC 1.8.0 でも、正常版の遷移条件は各74状態、不変条件は44状態の探索で成立した。故障版は再開位置と次のイベントについて、両方の遷移条件に違反した。

## 共有ログと購読者別の再開位置

ログの順序は共有し、確定位置・次の送信位置・未確定イベントは購読者ごとに保持する。ある購読者が処理を確定しても、他の購読者の位置は動かない。進捗が異なる二つの購読を切断し、再接続を両方開いてからそれぞれの次のイベントを照合する。対照は、再接続に全購読者の最大位置を使う方式と、確定時に他の購読者の位置まで更新する方式。

HTTP で二購読を開き直し、位置2の購読者にはイベント3、位置1の購読者にはイベント2を届けた。最大位置で再開する故障では後者にもイベント3が届き、全位置を書き換える故障では最初の確定で他方の位置まで1になった。明示検査器と参照評価器では、最大位置を使う故障は再開までが最短6手、欠落した配信までが7手。全位置を書き換える故障は3手。範囲は共有イベント3件、購読者2つ、購読者ごとに未確定イベント1件まで。

TLC 1.8.0 でも、正常版の遷移条件は各392状態、不変条件は196状態の探索で成立し、二つの故障は対応する条件に違反した。単一購読と二購読で NDJSON の位置を読む試験用コードを共有する。

## 遅い購読を残したまま共有ログを圧縮する

削除済みの最後の位置を境界とする。有効な購読の確定位置を越える削除は見送る。期限到達と購読の失効を別操作にし、失効後はその購読が圧縮を妨げない。再接続時の位置が境界より小さければ欠落を報告する。スナップショットを取り直せば購読を再開できる。対照は先行する購読者の位置で削除する方式と、欠落を通知せず再接続を許す方式。

SQLite の試験では、位置0の購読を保護している間は位置2までの削除を見送り、期限に達した購読を失効させてから削除した。位置0の再接続は409を返し、境界と同じ位置2の購読はそのまま再開した。スナップショットを取得すると旧購読も位置2に移り、保護を再開した。先行側の位置で削除する故障は接続試験の3手目、欠落を隠す故障は7手目。明示検査器と参照評価器の最短反例はそれぞれ2手と5手。範囲は購読者2つ、固定ログ2件、期限到達は論理操作。

TLC 1.8.0 でも、正常版の不変条件は693状態、遷移条件は各1,386状態の探索で成立し、二つの故障は対応する条件に違反した。

## フィルター付き購読の進捗通知

購読対象のイベントと、対象外を読み飛ばした位置を分ける。対象外しかない区間は進捗通知で確定位置を押し上げられる。未確定の対象イベントを残して走査が先へ進んだ場合、通知できる位置はそのイベントの直前まで。切断したら確定済み位置から読み直す。対照は進捗通知を無視する方式と、未確定イベントを越えて走査位置を確定する方式。

対象外の位置1では適用件数を増やさずに位置を確定し、その区間を削除した。対象の位置2を保留したまま位置3まで走査したとき、進捗通知で確定できる位置は1だった。通知を無視する故障は3手目、走査位置をそのまま通知する故障は7手目で検出した。後者は再接続をさらに実行すると、位置2を適用しないまま位置4を受け取った。明示検査器と参照評価器の最短反例はそれぞれ3手と4手。固定ログ4件、フィルター1つ、未確定イベント1件までを観測した。

TLC 1.8.0 でも、正常版の遷移条件は128状態、不変条件は各64状態の探索で成立し、二つの故障が対応する条件に違反した。

## 共有 HTTP リクエストと呼び出し元ごとのキャンセル

同じ取得を待つ呼び出し元は一つの HTTP リクエストを共有する。キャンセルした呼び出し元だけに取り消し結果を返す。最後の待ち手が離れた場合だけ共有リクエストを中断する。共有処理が先に完了した場合は、後から来たキャンセルで結果を書き換えない。対照は、最初のキャンセルで共有リクエストを中断する方式と、最後のキャンセルでも中断しない方式。ローカル HTTP で実際の接続の終了を観測する。

HTTP 試験ではどちらの操作列でも元の取得要求は一件だけ届いた。片方だけがキャンセルすると残った呼び出し元に本文が届き、二人ともキャンセルするとサーバーで接続が完了前に閉じた。共有処理の完了に遅れて届いたキャンセルと、中断後の完了の試行は確定済み結果を変えない。最初のキャンセルで中断する故障は接続試験の3手目、最後でも中断しない故障は4手目。明示検査器と参照評価器の最短反例はそれぞれ3手と2手。範囲は取得キー1つ、基礎リクエスト1件、待ち手2人。

TLC 1.8.0 でも、正常版の遷移条件は各24状態、不変条件は14状態の探索で成立し、二つの故障は対応する条件に違反した。

## 同じ取得キーを再利用したときの後処理

共有取得のキーと、そのキーで始まった処理の世代を分ける。中断時は登録を解除して新しい取得を許す。すでに完了した Promise の後処理は、自分がまだ登録の所有者である場合だけその登録を消す。ローカル HTTP の実際の中断後に Promise の後処理を保留し、新しい取得を始める。対照はキーだけで削除する方式。

古い取得を中断して同じ URL で新しい取得を開始した。その後で古い Promise の後処理を実行し、新しい登録が残ることを確認した。正常版の後続呼び出しは新しい本文を受け取り、HTTP 要求数は2件。キーだけで削除する故障は4手目で登録を失い、その状態から後続の呼び出しを実際に行うと3件目の要求が届いた。明示検査器と参照評価器では、古い後処理で削除する故障の最短反例が4手、所有者自身の削除を省く故障が3手。正常モデルの範囲は同じキー1つ、取得世代2つ、合流する後続呼び出し1つ。

TLC 1.8.0 でも、正常版の各条件が53状態の探索で成立し、二つのモデル上の故障は対応する条件に違反した。

## 子タスクの失敗とグループの終了

子の処理が失敗した時点で、実行中の兄弟にキャンセルを送る。各子が後片付けを終えた時点を別操作にする。親はすべての子が終了してから、最初に観測した失敗を返す。対照は兄弟のキャンセルを省く方式と、失敗した子の後片付けが終わっただけで親を戻す方式。Promise の後片付けをテストから個別に解放する。

正常版は両方の `finally` が終了したあとに、失敗した子が投げた Error オブジェクトを返した。どの子も失敗しない場合も両方の終了を待つ。兄弟にキャンセルしない故障は1手目、`Promise.all` だけで早く戻る故障は2手目に検出し、明示検査器と参照評価器も同じ最短反例を返した。終了処理を弱公平とした明示検査器では失敗から親の復帰に至り、公平性を外すと復帰しない反例が出た。範囲は親1つ、子2つ、最初の失敗1件。実装では後片付けの開始と終了を別々に観測した。

TLC 1.8.0 でも正常版の各条件が25状態の探索で成立した。早い復帰、キャンセルの欠落、終了処理の公平性を外した場合に、それぞれ対応する条件に違反した。

## 親のキャンセルと子の失敗の競合

親からのキャンセルと子が報告する失敗を別の操作にする。ここでは先に受理した理由で終了を確定する。通知を受けた子がまだ実行中なら、その子自身の失敗も報告できる。報告は記録するが、親の終了理由は上書きしない。キャンセルの通知と子が受け取って停止する操作を分け、親は両方の後片付けの終了を待つ。対照は、後から届いた親の要求または子の失敗で確定済みの理由を置き換える方式。

Promise と AbortSignal の試験では、親のキャンセルが先の場合と子の失敗が先の場合をそれぞれ再現した。どちらでも子の報告は残り、最後の子が終了するまで親は理由を返さなかった。後の理由で上書きする故障はどちらも2手目に検出し、そのまま後片付けを終えると実際に違う理由が返った。明示検査器と参照評価器の最短反例も2手。範囲は親1つ、子2つ、親のキャンセル1回。

TLC 1.8.0 でも正常版の3条件が各66状態の探索で成立し、親または子が後から理由を上書きする二つの故障が同じ遷移条件に違反した。

## 後片付けで発生した失敗の集約

作業の失敗と各子の後片付けの失敗を別に保持する。親は最後の後片付けが終わってから、作業の失敗を主原因として後片付けの失敗もすべて返す。作業に失敗がなくても、後片付けに失敗した場合はエラーを返す。試験では Promise の `finally` を個別に終了させ、親が返した AggregateError の原因とエラー集合を読む。

Promise の試験では、二つの後片付けのうち一方を先に失敗させても親が待ち続け、最後の子が終了してから `AggregateError` を返した。その `cause` は作業時の Error オブジェクトで、`errors` には後片付けの Error が二つ入った。作業が成功して後片付けだけ失敗した場合も、後片付けの Error を返した。失敗一覧を落とす方式と主原因を置き換える方式は接続試験の3手目に検出し、明示検査器と参照評価器の最短反例も3手だった。範囲は子2つ、作業の失敗1件、子ごとの後片付けの失敗1件まで。

TLC 1.8.0 でも、正常版の4条件が各25状態の探索で成立し、失敗一覧を落とす故障と主原因を置き換える故障を検出した。

## タスクグループの終了と子の追加

登録を閉じる操作を、新しい子を受理できる最後の境界にする。閉じる前に受理した子は停止待ちの対象に含め、閉じた後の追加は作業を起動する前に拒否する。対照は、登録を閉じる前に待機対象を固定する方式と、閉じた後も登録を受け付ける方式。Promise の開始と終了を個別に観測する。

閉じる前の追加は実行され、最後の子が終わるまで親が待った。閉じた後は登録が拒否され、追加の子は開始しなかった。前もって待機対象を固定する故障は3手目、閉じた後も受理する故障は2手目で検出した。後者は先行する子だけを完了させると、追加の子が残ったまま親の Promise が完了した。明示検査器と参照評価器の最短反例はそれぞれ3手と2手。明示検査器では各子の終了を弱公平とすれば親の復帰に至り、仮定を外すと保留の反例が出た。範囲は初期の子1つ、追加の試行1回、受付を閉じる操作1回。

TLC 1.8.0 でも正常版の4条件が各14状態で成立し、遅い受理、早い復帰、公平性を外した場合の停止を、それぞれ対応する条件の違反として検出した。

## ワーカープールの停止と実行枠待ち

停止時は実行中の仕事を待ち、実行前の待機と予約には取り消し結果を返す。実行枠の予約とワーカーへの送信を分ける。停止で予約を取り消しても予約時に作ったコールバックは届くため、送信直前にプールの状態と予約を確認する。対照は待機中の仕事を取り消さない方式と、古い予約から停止後に仕事を起動する方式。Node.js のワーカースレッドが実際に受け取った開始・終了メッセージを照合する。

Node.js の試験では、実行中の仕事がある状態で停止すると待機中の仕事だけを取り消し、先に実行した仕事の終了を待った。予約後に停止する順では、遅れたコールバックを実行しても開始メッセージは届かなかった。稼働中の同じコールバックはワーカーで実際に開始・完了した。接続試験で取り消し漏れは1手目、停止後の開始は4手目に検出した。明示検査器と参照評価器ではこの二つに加えて実行中のまま停止する故障も検出し、最短反例は順に1手、4手、2手だった。範囲は実行枠1つ、仕事2件、予約のコールバック1件。

TLC 1.8.0 でも正常版の遷移条件は各19状態、不変条件と時相条件は各13状態で成立した。待機の取り消し漏れ、停止後の起動、実行中のまま停止する故障を検出し、仕事の終了を弱公平とする仮定を外すと停止に至らない反例が出た。

## ワーカーの異常終了と実行枠の回収

ワーカーの終了、実行中の仕事の結果、割り当て枠を別状態にする。応答前に異常終了した仕事は失敗として記録し、枠を解放する。待機中の仕事は新しいワーカーで開始する。対照は終了を成功と見なす方式と、失敗を記録しても枠を解放しない方式。Node.js のワーカースレッドがエラーを投げ、非ゼロの終了コードを返したことを観測する。

Node.js の実行では、元のワーカーのエラーと非ゼロ終了を待ってから、代替ワーカーへ待機していた仕事を送った。正常版は元の仕事が失敗、次の仕事が完了になった。終了を成功と見なす故障と枠の解放漏れは1手目に検出した。解放漏れの後も操作を続けると、代替は `online` になっても仕事を開始できなかった。明示検査器と参照評価器の最短反例はいずれも1手。範囲は実行枠1つ、仕事2件、元のワーカーの異常終了1回。

## ワーカーが応答前に終了した仕事を再試行する

永続的な書き込みを伴う仕事では、ワーカーが異常終了しても、呼び出し元から確定の有無は判別できない。呼び出し元の結果を `Unknown` とし、永続化した効果と受領記録、実際に返した応答を独立した状態にする。初回試行の終了と代替での再試行を操作とし、SQLite のトランザクションを一つの確定境界とする。再試行は既存の受領記録を使い、記録がなければ効果と受領記録を同時に確定する。効果の重複は有限の `Nat` の件数で観測できる。

参照評価器が生成した二つの1手の到達経路を Node.js のスレッドで再生した。コミット前に異常終了した場合、開き直した SQLite に効果も受領記録も残らなかった。コミット後の異常終了では両方が残り、呼び出し元には応答がなかった。代替ワーカーの実行後は、どちらも効果1件と同じ受領結果になった。明示検査器と実行試験は、確定済みの効果の重複を2手目、効果だけの確定と終了時の失敗への誤分類を1手目で検出した。

時相条件は `retry` が継続して有効なら実行されると仮定する。明示検査器と TLC 1.8.0 ではこの公平性を外すと `Unknown` に留まる反例が出る。TLC は正常版の4到達状態で安全性4条件と時相条件を確認し、三つの故障でも明示検査器と同じ違反を返した。範囲は仕事1件、元の試行の異常終了1回と代替による再試行1回。タイムアウト後に元のワーカーも実行を続ける競合は次の題材にする。

## 旧試行の書き込みと応答を独立に拒否する

タイムアウトしたワーカーが動き続ける場合を、異常終了のモデルと別に扱う。仕事 ID は変えず、代替の起動時に現在の試行 ID を切り替える。受領記録には書き込んだ試行を残し、返信では応答元の試行と受領記録の作成元を別々に持つ。SQLite では試行 ID の照合と書き込みを同一トランザクションに入れ、応答を呼び出し元へ渡す時点で現在の試行を再確認する。

参照評価器から得た二つの到達経路を、二つの Node.js ワーカースレッドで再生した。旧試行が未確定のまま交代した経路では、旧試行の書き込みが拒否されてから代替が確定した。旧試行が交代前に確定していた経路では、代替がその受領記録を返し、代替の応答のあとで届いた旧試行の応答は受理されなかった。どちらも台帳は1件。二つの検査を片方ずつ外すと実行照合は2手目と5手目で違反を検出した。明示検査器・参照評価器・rprob の最短反例は2手と3手。後者では代替の応答を待たずに旧試行の応答を受理するだけで違反する。TLC 1.8.0 と rprob は正常版の安全性6条件で一致し、二つの故障でも対応する性質だけが破れることを、書き込みと応答の拒否を個別に尋ねて確認した。

モデルは仕事1件と試行 ID 2個を対象にする。タイムアウトは時間経過を待たず、試行の交代操作として実行した。既存の型と操作のガードで両方の境界を記述できた。仕事 ID と試行 ID の対応を持つ複数件のモデルでは、台帳・受領記録・配送を別の部品にしたときの参照方法が設計課題になる。

## デックの最後の仕事を一人だけが取得する

候補を読む操作と、キューから仕事を取り除いて取得を確定する操作を分ける。所有者は末尾、もう一方のワーカーは先頭を優先する。候補を読む時点でその端が空なら残った端を調べる。同じ候補を両者が読み取った状態もモデルに残し、確定時にその仕事がキューにあることを確認する。仕事ごとの取得者を集合で保持すると、全件がキューまたは取得記録に残る性質と、各仕事の取得者が高々一人である性質を個別に検査できる。

idealis-check が生成した「異なる両端を読む」2手と「最後の1件を両者が読む」4手の経路を Node.js のワーカースレッドで再生した。確定順を両方試し、最初は両者がそれぞれ成功し、最後の1件では先に確定した側だけが成功した。確定要求を両スレッドに順序を指定せずに送った試験でも、取得1回と未取得1回を観測した。CAS を無条件の書き込みに替えた故障では6手目に二重取得した。参照評価器・明示検査器・rprob の最短反例も6手だった。TLC 1.8.0 は正常版の32到達状態で安全性4条件の成立を確認し、故障版で二重取得と取得済みの仕事に対する再取得を検出した。この故障でも全件がキューまたは取得記録に残るため、全件の保存と取得者の一意性にはそれぞれ条件が要る。

モデルの範囲は追加投入のない固定2スロット。共有メモリの実装はスロットごとの CAS を用い、リングの再利用、伸長、メモリ順序の差は扱っていない。

## リングの位置を再利用しても古いチケットは失効する

物理スロットと仕事のチケットを別の型にする。三つのチケットを左・右・左に割り当て、左を取り出してから次のチケットを掲載する。読み手が把握したチケットと現在のスロットの値を取得時に比較する。対照は位置だけを指定して現在の仕事を取り出す方式。公開済みチケットの保存と一意取得は、この故障でも成立するため、古い候補が新しい仕事を消費しない性質を別に置く。

参照評価器が生成した4手の到達経路を共有メモリと実スレッドで再生した。両方の設定で同じ位置に次のチケットが出るところまで観測が一致した。通常の CAS は古い候補を拒み、候補を読み直すと新しい仕事を取得した。位置だけを指定する原子的な交換では5手目で次のチケットを誤って取得した。右スロットに載った仕事はどちらでも残った。参照評価器・明示検査器・rprob の最短反例は5手。TLC 1.8.0 は正常版の157到達状態で安全性6条件の成立を確認し、位置だけを比較する故障版でも取得者の一意性とチケットの保存が成立することを確認した。

取得後の記録を取得前のチケットで照会しようとして、`after(before(reader.observed).claimed)` が状態式の位相指定の入れ子として拒否された。前後で共通のチケットを量化し、前状態でチケットを照合して後状態で取得者を読む形を採用した。この書き方をチートシートに加え、前状態の値に名前を付けて後状態で参照する構文を候補に残した。今回は固定2スロットと一度の再利用が対象。仕事の本文とチケットを別のメモリに置く公開手順は次に扱う。

## リングの本文を書き終えてからチケットを公開する

スロットの予約・本文の書き込み・チケットの公開・本文の読み取りを別の操作にする。本文はフィールドからチケットへの関係で記述し、全フィールドが新しいチケットに対応した状態で公開する。読み手が見たチケットと実際にコピーした本文は別状態にする。公開操作にだけ条件を付けても、予約や書き込み中にチケットが見えてしまう経路は検査できないため、公開中の本文の完全性と読み手の受領内容を不変条件にした。

モデルが生成した部分書き込みと公開済みの経路を、生産者と消費者の Node.js ワーカースレッドで再生した。正常版は一方だけを書いた時点では取得せず、公開後に両方の新しいワードを読んだ。予約時に公開する故障は1手で検出し、続く読み取りでは両方とも旧本文だった。ヘッダーの直後に公開する故障は2手で検出し、続く読み取りでは新しいヘッダーと古いデータが混ざった。参照評価器・明示検査器・rprob の読み取りの最短反例はそれぞれ2手と3手で、TLC 1.8.0 も両方の違反を確認した。ヘッダー直後に公開する故障では `publish` に限定した条件は成立したままで、`idealis-check dead-code` は探索を完了し `publish` を到達不能と判定した。

確認範囲は再利用済みの1スロット、1回の新規公開、2ワード、1回の成功読み取り。実スレッドの実行順を制御し、JavaScript のアトミック操作で値を読んだ結果を比較した。メモリ順序自体の検証は未実施。読み手が本文をコピーし終える前に生産者が次の書き込みを始める競合は次に扱う。

## 本文のコピーが完了するまでリングのスロットを保持する

スロットの所有状態と読み手の進行を分ける。読み手は公開済みスロットを確保し、2ワードを個別にコピーする。返す本文がそろってから解放する。生産者の再利用要求はコピー中でも発行でき、空きスロットを獲得できたときだけ書き込む。所有権が残っている状態と、返す値が同じ世代から来たことは別々に検査する。

参照評価器が生成したヘッダーの直後で読み手を止める経路を、Node.js の生産者・読み手スレッドで再生した。通常版は途中の再利用を拒み、読み手が返した後の再利用に成功した。返したコピーには旧世代の2ワードが残った。ヘッダー直後の早期解放では2手目に所有権が失われ、4手目に読み手のコピーが新旧混在になった。実スレッドで返却まで進め、同じ混在を確認した。参照評価器と明示検査器では、所有権の喪失・混在・混在した本文の返却をそれぞれ2手・4手・5手で検出した。TLC 1.8.0 でも同じ3条件の違反を確認し、正常版は4条件が成立した。範囲は1スロット、読み手1人と生産者1人、再利用1回。

このモデルには11個の列挙値がある。本文の関係はフィールド2種とチケット2種の組だけだが、rprob は全体8 atom の二項関係の上限で未対応を返した。型ごとの上限を改善する候補の確認用モデルに加えた。

## rprob の二項関係を実際に使う順序対で表す

リングの読み取りモデルでは11 atom のうち、本文の二項関係に使うのはフィールド2種類と世代2種類の4組。文法側で型をまとめる必要がないよう、rprob 側で関係の宣言と式が取りうる組に共通のビットを割り当てる。8 atom 以下のモデルは固定行列を使い、大きいモデルでは直積・join・行の置き換えをビット間の演算に変換する。候補の列挙順は宣言順から決まるので、ビットの割り当てとは独立に維持する。

対象範囲は全体64 atom と、宣言・式の展開を合わせた順序対64組。`set`・`some` の候補ドメインは20組まで。正常版と早期解放版、保存先の切り替え、未使用の列挙値を加えた既存の関係モデルを、予算切れを含む複数の予算で参照評価器と照合した。リングの早期解放では本文が混ざる反例が4手、混ざった本文を返す反例が5手で一致した。9行の候補列挙と、順序対64組を受理して72組を拒否する境界も確認した。

## タイムアウトと停止確認を分けてスロットを回収する

本文をコピー中の読み手は、応答を待つ側がタイムアウトしてもスロットを保持する。再開した場合は元の本文を読み終えて解放し、停止した場合は停止を確認してから回収する。代替が所有した後に届く解放通知には、通知に記録された旧世代と現在の所有者を比較する。停止確認と、そこから回収するまでの待ちを別の状態として表す。

Node.js の実スレッドで旧ヘッダーをコピーした状態から、タイムアウト後の再開と、終了イベントを確認してからの回収を再生した。タイムアウトだけで回収した故障では、旧ワーカーが再開して新世代のデータを読み、本文が混ざった。古い解放の所有世代を照合しない故障では、代替への割り当て後に所有権が消えた。遅延した解放は、旧ワーカーの世代を保持した制御側の処理として発行する。

範囲は1スロット、旧読み手と代替1人ずつ、再割り当て1回。タイマー自体は動かさず、タイムアウトを外部イベントとして入力した。停止後の回収には `reclaim` の弱公平性を仮定する。明示検査器と TLC 1.8.0 ではこの仮定を外すと停止済みのまま所有が残る。安全性の反例は、早期回収による所有の喪失が1手、本文の混在が3手、世代を見ない遅延解放が5手で、参照評価器・明示検査器・rprob で一致した。rprob は時相条件を対象外として報告した。複数の読み手が同時に本文を参照し、一人分だけを停止後に回収する場合は次に扱う。

## 読み手ごとに共有スロットの参照を回収する

読み手の参照集合と、再利用の判定に使う参照件数を別状態にする。停止確認だけでは参照を消さない。回収時に停止した読み手がまだ参照を持っている場合にだけ、その参照を外して件数を減らす。参照を一括で消すと、件数と集合は一致していても生存中の読み手の参照を失う。同じ通知を再処理して件数だけを減らすと、集合には読み手が残る。対応する二つの条件を独立に検査する。

二つの Node.js スレッドがヘッダーを読み終えたところから、一方を終了させた。正常版では重複した回収は状態を変えず、残った読み手は元のデータを取得した。残りの参照を解放すると共有スロットを再利用できた。一括解除と二重減算は実行照合の2手目と3手目に検出し、どちらも続けて再利用すると残った読み手が新しいデータを受け取った。参照評価器・明示検査器・rprob では、本文の混在の最短反例は一括解除が4手、二重減算が5手だった。TLC 1.8.0 でも両方の混在を検出し、一括解除では集合と件数の一致が保たれることを確認した。

範囲は1スロット・当初の読み手2人・再利用1回。参照件数は0・1・2の列挙とし、rprob でも関係式として検査できる。試験は操作境界で共有メモリを観測し、ビットの解除と件数の減算の途中はモデル化していない。公開を見た読み手が参照を登録する前に世代が変わる競合は次に扱う。

## 退役と世代を参照登録の時点で検査する

読み手が公開中の世代を観測する操作と、共有スロットへの参照登録を分ける。参照登録で要求するのは、観測した世代が現在の世代であり、いまも参照を受け付けていること。退役は新しい参照の受付だけを閉じ、登録済みの参照は解放を待つ。実行側は世代・受付・登録を一つの共有整数に置き、条件を確認した同じ値を CAS の比較に使う。

参照評価器が生成した「観測後に退役」「観測後に再利用」「登録後に退役」の経路を Node.js の実スレッドで再生した。通常版は最初の二つを拒否し、再利用後に世代を読み直せば登録できた。三つ目では解放前の再利用が止まり、解放後にだけ進んだ。受付確認を外すと退役済みへの登録が3手目、世代の確認を外すと新世代への誤登録が4手目に検出された。両方の最短反例は参照評価器・明示検査器・rprob で一致した。TLC 1.8.0 でも正常版の5条件が成立し、故障版では片方の検査だけが破れることを確認した。

1スロット・1読み手・2世代を対象とし、退役と再利用を操作境界で発生させた。登録を試みるスレッドの CAS ループの途中で起きる割り込みは今回の試験範囲に含めていない。

## Wasm のメモリ増設後にビューとアドレスを照合する

バッファの世代、ページ数、JavaScript 側のビュー、読み取りアドレスを別々の状態として持つ。ページ数が変わらなくてもバッファが変わるので、読み取り時にビューが現在のバッファを指していることを確認する。元のアドレスの値を読む条件は、ビューの更新と別に検査する。[WebAssembly JavaScript Interface](https://webassembly.github.io/spec/js-api/#dom-memory-grow)

1ページで始まる非共有の固定長メモリを持つ Wasm モジュールで、0ページと1ページの `memory.grow` 命令を実行した。どちらも古い `ArrayBuffer` の長さは0になった。増設前の読み取りは全設定で一致し、増設後に古いビューを使う設定は値を取得できなかった。現在のバッファにビューを作り直して隣のアドレスを使う設定は別のバイト値を返した。最短反例はいずれも3手で、参照評価器・明示検査器・rprob の結果が一致した。TLC 1.8.0 でも、古いビューを使う故障ではアドレスが正しいまま、隣のアドレスを読む故障ではビューが正しいまま、それぞれ別の条件が破れた。

試験範囲は Node.js の非共有・固定長バッファと1回の成功した増設。共有メモリの古いビューが保持する範囲は次の題材にする。

## 共有 Wasm メモリの固定長ビューが読める範囲を分ける

固定長の共有バッファでは、増設前のビューも既存ページの同じ記憶領域を参照し続ける。ビューの長さは増えない。モデルではバッファの有効性を世代の一致で判定せず、メモリとビューそれぞれの範囲を持つ。既存ページの読み取りはビューを作り直さず、増設ページの読み取りは現在のバッファにその位置があるときにビューを更新する。[WebAssembly Threads JavaScript Interface](https://webassembly.github.io/threads/js-api/#memories)

Node.js の別ワーカーへ共有の `WebAssembly.Memory` を渡し、1ページから2ページに増設して両ページに書き込んだ。古いビューの長さは1ページのままで、先頭ページの更新を読み取れた。増設ページからはビューを更新した後に値を取得した。先頭ページをコピーして保持する故障では古い値が返り、短いビューを使い続ける故障では増設ページの値を取得できなかった。参照評価器・明示検査器・rprob はそれぞれ最短3手の反例を返し、TLC 1.8.0 でも両方の違反を確認した。

範囲は固定長の共有バッファ、増設1回、別ワーカーによる書き込みの完了後の読み取り。増設と2回の書き込みは一つのモデル操作で、途中状態と可変長の共有バッファは今回の検査範囲に含めない。

## Wasm の出力領域と保存した結果を分ける

出力アドレスとメモリが有効でも、次の呼び出しが同じ場所を書き換える。呼び出し直後の出力、保存時の値、その後に読み出せる保存結果をモデルで分ける。保存直後の結果が正しい条件に加え、以降の呼び出しが保存結果を変えない遷移条件を持つ。

参照評価器から「最初の呼び出し → 保存 → 次の呼び出し」の操作列を生成した。同じアドレスを返す Wasm の2回の実呼び出しで、バッファとアドレスは一致した。コピーの保存では前回の値が残り、ビューの保存では3手目に次の値へ変わった。参照評価器・明示検査器・rprob は最短3手の違反を返し、TLC 1.8.0 でも保存直後の条件は成立する一方で、以降の保持条件が破れた。今回のモデルは固定1バイトの出力が対象。

idealis 自身でも `createPortableWasm` と配布対象の Rust コアを使い、長さ1と長さ2の削除候補を順に取得した。長さ2では候補が3件になり、先に保持した長さ1の結果は1件のまま残った。この実行はデコード済み結果の保持を確認しており、Rust コアの二つの応答が同じアドレスを使ったかは測っていない。

## Wasm の増設結果とビューの有効期間を分ける

上限を超える増設は、Wasm 命令では `-1` を返し、JavaScript API では `RangeError` を送出する。どちらも失敗前のバッファとページ数を保つ。モデルでは成否・呼び出し口ごとの結果・バッファの世代・キャッシュしたビューを別の状態にする。成功直後は古いビューが残り、次の読み取りが現在のバッファを取得する。[WebAssembly JavaScript Interface](https://webassembly.github.io/spec/js-api/#dom-memory-grow)

上限2ページで、最初は1ページの実 Wasm モジュールを使った。両方の呼び出し口について、2ページの増設失敗、1ページの増設成功、上限到達後の再失敗を実行した。失敗後も同じバッファから元のバイトを読めた。失敗時にビューを捨てる故障では次の読み取りができず、JavaScript の例外を命令の `-1` と同一視する故障では読み取りはできても結果が一致しなかった。参照評価器・明示検査器・rprob の最短反例は、ビューの消失が2手、戻り値の混同が1手で一致した。TLC 1.8.0 でも正常版の5条件と二つの故障を独立に照合した。モデルは非共有・固定長のメモリと設定上限による失敗を対象にする。

## Worker へのバッファの転送とコピーを送信時点から照合する

二つの方式で、送信側の値、配送待ちの値、受信側の値を区別する。転送は送信時に送信側のビューを失効させる。コピーは送信時の値を配送待ちに固定する。受信側の更新が送信側の値を変えない性質も独立に検査する。[Node.js Worker threads](https://nodejs.org/api/worker_threads.html#considerations-when-transferring-typedarrays-and-buffers)

Node.js の `MessageChannel` でデータを送り、別の制御メッセージでワーカーに受信を指示した。転送では受信前に同じ `ArrayBuffer` を指す送信側の二つのビューが失効した。コピーでは送信から受信までの間に送信側を書き換えても、受信側は送信時の値を得た。受信側から書き換えても送信側の値は残った。転送リストの指定ミスは送信時、コピーを受信の直前まで遅らせる故障は受信時に観測できた。参照評価器・明示検査器・rprob では転送リストの指定ミスが1手、送り手の変更による配送待ちの値の書き換えが2手の最短反例になった。TLC 1.8.0 も三つの故障を検出した。

範囲は個別に確保した非共有の `ArrayBuffer` 1個、送信1回、配送1回。共有バッファと転送を拒否したときの状態は今回の範囲に含めない。配送待ちの値はモデルでは保持し、実行照合では受信時の値で確かめる。

## Worker が転送を拒否しても元のバッファから再送できる

送信結果、送信側が保持するバッファ、配送待ち、受信済みを別の状態にする。拒否時は送信側と配送待ちを両方保つ。修正後は左だけを転送し、右をコピーして同じ元データの両方を受け取る。[HTML の転送付き構造化シリアライズ](https://html.spec.whatwg.org/multipage/structured-data.html#structuredserializewithtransfer)

Node.js では転送リストの重複、複製できない関数、リスト後半に置いた転送禁止のバッファを試した。いずれも `DataCloneError` で、送信側の二つの値は残った。同じポートに確認用メッセージを流し、その手前に拒否されたデータが届いていないことをワーカーで観測した。修正後の再送では左のビューだけが失効し、受信側は両方の値を得た。検証前に左を失効させる故障は送信直後に、先にデータをキューへ入れる故障は受信確認時に検出した。二つの故障は参照評価器・明示検査器・rprob でいずれも最短1手。TLC 1.8.0 も対応する条件の違反を返し、もう片方の条件が成立することを確認した。対象は Node.js の `MessagePort` とこの三つの入力。

## Worker への転送と受信確認を分ける

送信が返ったときに分かるのは、元のバッファを手放したことまで。相手が受け取った事実と、その確認応答が届いた事実は別に保持する。受信前に切断した場合も、受信後に応答を返さず切断した場合も、呼び出し元の結果は `Unknown` になる。確認応答の後の切断は確認済みの結果を変えない。[Node.js MessagePort の close](https://nodejs.org/api/worker_threads.html#portclose)

Node.js の実ワーカーで、受信前の切断、受信後かつ応答前の切断、応答を受け取った後の切断を試した。受信とポートの終了イベントを観測し、アプリケーションの確認応答はデータのポート経由で受け取った。いずれの経路でも元のビューは失効したままで、元のバッファを使った再転送は拒否された。ポートの内部キューはモデルの状態として持つ。閉じたポートを直接調べる試行は Node.js の異常終了で終わったため、実行試験ではアプリケーションでの受信と終了イベントを観測する。送信直後に確認済みとする故障は1手、応答のない切断を未処理の確定とする故障は2手で、参照評価器・明示検査器・rprob が一致した。TLC 1.8.0 でも両方の違反を確認した。

## 往復転送したバッファは新しいビューで受け取る

送り手の旧ビュー、Worker のビュー、転送中の値、送り手が新しく受け取ったビューを別の状態にする。返送側も転送時に自分のビューを手放す。送り手へバイトが戻っても最初のビューの有効期間は終了したまま。新しいビューの変更が旧ビューに反映されないことを操作条件として記述する。

Node.js の実ワーカーで片道ずつ転送し、Worker で更新したバイトを送り手へ返した。新しいビューで値を読み書きでき、両側の旧ビューでは値が取れなかった。返送をコピーに替えた故障では Worker 側の旧ビューが返送後も読めた。返ったビューを古いアプリケーションのハンドルに結び直す故障では、そのハンドル経由で新しい値が読めた。後者でも転送済みの実際の旧 `ArrayBuffer` は切り離されたまま。確認範囲は専用の非共有バッファ1個と1往復。参照評価器・明示検査器・rprob では、更新操作を省けるため返送のコピー誤用は最短3手、古いハンドルへの結び直しは最短4手で検出した。TLC 1.8.0 でも正常版の6条件と両方の故障を照合した。

## 構造化コピーでメッセージ内の共有参照を維持する

フィールドが指すオブジェクトと、そのオブジェクトに入っている値を、別の二項関係で記述する。二つのフィールドが同じオブジェクトを指す性質、同じ値を持つ第三のオブジェクトが独立している性質、送り手と受け手のオブジェクトが分離している性質を検査する。[HTML Standard の構造化シリアライズ](https://html.spec.whatwg.org/multipage/structured-data.html#structuredserializeinternal)

Node.js の実ワーカーに三つのフィールドを含むメッセージを送った。正常版では受信側が一方のフィールドを更新すると同一オブジェクトを指すもう一方に反映され、初期値が等しい第三のフィールドには伝わらなかった。送信側で後から第三の値を変更しても受信側には伝わらなかった。フィールドを個別にコピーする故障では伝わるべき更新が伝わらず、値が等しいオブジェクトを統合する故障では第三のフィールドまで変わった。参照評価器・明示検査器・rprob は、どちらの故障も同一性の違反を1手、書き換えの結果の違反を2手で検出した。TLC 1.8.0 も正常版の8条件と両方の故障で一致した。範囲は1メッセージ・フィールド3個・送信側2オブジェクト。オブジェクト間に循環がある場合は次の題材にする。

## 構造化コピーで循環をコピー側に閉じる

オブジェクトの参照をノード間の二項関係で表す。二つの辺をたどった先がコピー側の根かを `target.edges.edges = target` で確認する。戻り辺の有無と、元のノードを参照しない性質を分け、辺をたどって更新したときの両側の値も検査する。

Node.js の実ワーカーに相互参照するオブジェクトを送ると、二つの辺をたどった先はコピーの根であり、その根を変更しても送信側は変わらなかった。Worker 側で戻り辺を取り除く対照では根に戻れなかった。戻り辺を元のオブジェクトにつなぎ直す対照は、同じ JavaScript 実行環境内で構造化コピーを包む処理として実行し、コピー側からの変更が元の値に伝わることを確認した。

参照評価器・明示検査器・rprob は、戻り辺の欠落と参照の混入を各1手、書き換え先の違反を各2手で検出した。TLC 1.8.0 でも正常版の6条件と二つの故障を照合した。範囲は2ノードの循環1つと更新1回。深さを固定せず到達集合を記述する場合は、このモデルで手書きした join を出発点に比較する。

## 参照グラフを固定2段の join と収束までの探索で比較する

固定2段では根と2段先までが得られる。探索では根を既訪問に入れ、次に調べる集合から既訪問ノードを除く。次の集合が空になった時点で検査する。根を含むことと、循環に入っても同じノードを調べ続けないことを、操作の状態として確認した。探索中の辺は固定した。

循環を含む JavaScript のオブジェクトグラフで、幅優先の各段をモデルに照合し、最終集合を別の深さ優先探索とも比較した。4段先に外部への辺を付けた場合、固定2段の判定は見落とし、最後まで探索した判定は検出した。外部への辺がない場合は安全と判定した。次は根を含む到達集合を式として書き、探索用の状態を持つ版と判定を比較する。

rprob は既定予算で未確定になる。関係の初期値が固定されていても、従来の候補列挙と予算をそろえるため、全候補数を先に計上する。上限を `100000000000000000` にした検査では探索が完了した。この設定では初期値を直接束縛し、候補数を予算から引いた後で到達状態を探索する。参照評価器の経路生成、明示検査器、rprob は、固定2段で分類する故障を最短8手、探索を早く打ち切る故障を最短2手で検出した。TLC 1.8.0 でも正常版の5条件と二つの違反が一致した。

## 到達集合を式で書く試作

探索の手順を検査する場合は既訪問集合と次に調べる集合を状態に持つ。現在のグラフの性質を調べる場合は、`reachableFrom(根の集合, 辺)` で根を含む到達集合を得る案を試す。推移閉包を辺だけに適用する案もあるが、今回は根の集合を直接受け取り、根を含める条件を一箇所で定める。入力は同じ有限 atom sort を両端に持つ関係と、その sort に属する根の集合。空の根からは空集合、空の辺からは根の集合を返す。

判定基準は循環があっても到達先が有限であること、到達不能な枝からは値が混ざらないこと、位相指定に従ってグラフを読むこと。固定2段および探索状態で書いた例と照合する。

## Node.js の I/O コールバックからキューに登録する

環境に接続する例として、`nextTick` をファイル I/O のコールバックと、その中で予約した microtask の両方から呼ぶ。I/O 直後の `nextTick` が先に走り、microtask の途中で登録した `nextTick` は残りの microtask の後に走るという契約を試す。最初の案では4種類を長さ4の有限列にしたが、長さ0から4までで341候補となり、検査器の1値型あたり64候補という上限で `idealis-check validate` が止まった。モデルでは `Position -> lone Callback` を使い、初期値は全位置が空、完了時は各位置に1件とする。照合時はこの関係を実測と同じ列へ射影する。観測境界を4つのコールバックが完了した時点に置くため、キュー内部の状態を公開する構文は要らない。既存の I/O バッチアダプターはコールバック名の型を引数にし、同じ操作と観測の形を使う。[Node.js のキュー仕様](https://nodejs.org/download/release/latest-v24.x/docs/api/process.html#when-to-use-queuemicrotask-vs-processnexttick)

Node.js v24.22.2 の `fs.readFile` で、I/O の `nextTick`、2件の microtask、入れ子の `nextTick` の順を観測した。入れ子のコールバックをその場で呼ぶ対照では、2件目の microtask より先に進んだ。実行時の照合と保存した観測の照合が、同じ1手目の差を返した。[I/O の照合試験](../../tests/model-patterns/patterns.test.ts)

## 探索中に参照グラフの版が変わる

グラフを差し替える操作と、探索が読むノードを一つ進める操作を分ける。旧版は `Root -> Middle`、新版は `Middle -> Target`。根を旧版で読み、中間ノードを新版で読むと、どちらの版でも根から到達できない `Target` が混ざる。探索開始時の版と公開時の版が違う場合は、訪問済み集合を空にして根からやり直す。観測対象は探索の途中と、最後に公開する集合。辺と版の更新、版の照合と公開はそれぞれ一回の遷移で行い、版の再利用は次の題材にする。

探索手順は `cursor` と `seen` で書き、公開条件は `seen = reachableFrom(Root, outgoing)` と版の一致で記述した。探索の手順を共有せず、根と辺から求めた集合で公開結果を検査できた。版が変わったときに `seen` を残す故障は、再試行時の遷移条件で最短5手、公開時の不変条件で最短7手。版照合の省略は両条件で最短4手。参照評価器・明示検査器・rprob がこの深さで一致し、TLC 1.8.0 でも両条件の違反を確認した。SAT は有界で不変条件の違反を確認した。

JavaScript のオブジェクトでは、モデルが出した5手の操作列で二つの版を混ぜ、根からやり直して新版の `Root` だけを公開した。同じ操作列で二つの故障を実行すると、どちらも最初の公開判定に当たる6手目で差が出た。更新のない対照では旧版の `Root` と `Middle` を公開した。[モデル](../../examples/model-patterns/worker-transfer/graph-version.ideal) · [実行試験](../../tests/model-patterns/graph-version.test.ts)

## 参照グラフの公開ラベルと更新世代を分ける

公開ラベルが `A → B → A` と戻るモデルを作る。グラフは順に `Root -> Middle`、空、`Root -> Target` とする。探索はラベルと内部世代を同時に取得し、公開時は内部世代で照合する。旧世代から得た集合の公開を拒否する遷移条件と、公開された集合が `reachableFrom(Root, outgoing)` と等しい不変条件を分けて記述した。有限の `Nat` に置き換えた版では明示検査器が不変条件を確認し、同じ5手の経路を生成した。rprob は整数値を対象外として返すため、複数検査器で比較するモデルには3世代の列挙型を選んだ。

参照評価器・明示検査器・rprob は、ラベルだけを比較する故障を遷移条件と不変条件の両方で最短5手で検出した。TLC 1.8.0 も同じ2条件の違反を検出した。SAT の Alloy 変換は、ラベルと世代の対応を表す等式の内部に条件式があるため対象外と返した。JavaScript では、旧版の `Middle` を読んでラベルが `A` に戻ったところまでの5手をモデルから生成した。この経路を再生すると、ラベルだけを比較する実装は6手目で `Middle` を含む結果を公開し、世代を照合する実装は再探索して `Root` と `Target` を公開した。今回の版照合と公開は一つの遷移。次はその間に更新を許した場合を試す。[モデル](../../examples/model-patterns/worker-transfer/graph-version-reuse.ideal) · [実行試験](../../tests/model-patterns/graph-version-reuse.test.ts)

## 等式に含まれる条件式を Alloy に変換する

公開ラベルの規則を `label = (if { generation = Second } then B else A)` と一箇所で書けるよう、Idealis の条件式を Alloy の `条件 implies 値 else 値` に変換する。ralloy では列挙時に該当する枝を評価し、SAT では条件を共有してタプルごとに該当する枝の有無を選ぶ。分岐全体を含意の組に展開して周囲の式を複製する必要がなく、二項関係の空の枝にも項数を伝えられる。条件内で数える場合も、従来の atom 数に応じた bit 幅と15 atom の上限を適用する。

同じ規則を含意2本で書いたモデルと比較し、通常版とラベル更新漏れの判定が明示検査器と ralloy で一致した。Alloy 6.2.0 の SAT4J でも通常版、ラベル更新漏れ、古い探索結果の公開をそれぞれ照合した。[検査器の照合](tests/engines.rs) · [ralloy の条件式テスト](../ralloy/tests/semantics.rs)

## 照合と公開を分け、公開時の状態を検査する

準備、照合、公開を別の操作にした。早い照合で一致していても、公表する操作までにグラフが更新される。公開の遷移条件は、記録した世代と到達集合を `before(generation)` と `reachableFrom(Root, before(outgoing))` に照らす。保存済みの記録については、記録された世代のグラフに対する不変条件を別に書く。そのため公開後に版が進んでも、公開時に正しかった記録を保てる。

SQLite の二つの接続で、モデルが生成した3手の後に公開を試した。同一の `INSERT … SELECT … WHERE` 文で現在世代を照合した場合は4手目で0行、再試行では新版の `Root` と `Target` を1行に保存した。事前の照合だけで書いた対照は4手目で旧版を公開した。公開後にグラフが変わる対照では、旧版の世代と集合を記録に残した。

参照評価器・明示検査器・rprob は公開の遷移条件で最短4手の違反を返し、TLC 1.8.0 も違反を返した。記録とその世代を照合する不変条件は故障版でも成立し、SAT も8ステップの範囲で成立と答えた。操作指定のある遷移条件は現行の SAT 対象外。故障の条件を定数 `true` と書いた試行では、Bool 用のシグネチャが加わって ralloy の宣言上限に達したため、公開のガードと同じ `phase = Checked` を使って再照合した。

公開の操作が継続して有効なら実行されるという弱公平性を仮定すると、照合済み状態から公開済みか再試行へ進む。明示検査器と TLC はこの性質を確認し、弱公平性を外すと照合済みのまま停留する反例を返した。[モデル](../../examples/model-patterns/worker-transfer/graph-publication.ideal) · [SQLite の実行試験](../../tests/model-patterns/graph-publication.test.ts)

## SAT で操作の前後を比較する

Alloy の各ステップで、前後状態を作れる操作の述語と遷移条件を照合する。`on publish` のように対象を指定した場合は、その操作の各引数を全称量化し、ガード・更新・フレームが前後状態に一致する呼び出しをすべて検査する。複数の操作や引数が同じ状態の組を作る場合でも、指定操作の違反を別の呼び出しで隠せない。操作を指定しない条件には実際の操作だけを含める。暗黙の待機と明示した no-op をこの方法で区別し、状態や操作ラベルのための変数を追加せずに済む。

両側の宣言が満たされる遷移に条件を適用する。宣言違反は `Declarations` が報告し、初期状態が空なら `empty` を返す。`after` は状態変数だけを次の状態で読み、操作の引数と静的な名前は保つ。要素数を使う遷移条件が SAT の15 atom 上限を超えた場合も、他の検査器での遷移検査と SAT の状態検査は利用できる。グラフ公開の例では正常版と照合漏れを8ステップの範囲で区別し、参照評価器・明示検査器・Alloy 6.2.0 の判定と一致した。[遷移の回帰試験](../idealis-check/tests/transition.rs)

## マルチパートの完了要求と公開を分ける

S3 型ストアの1キー・2部品を使う。アップロード状態と部品の集合をアップロード ID ごとに保持し、GET が見る公開済み ID を別の変数にした。完了要求では ID を保留し、公開する操作で状態を再確認する。中断後は古い完了要求を拒否し、公開済みオブジェクトを保つ。本文はこの試験で ID と部品番号に対応する固定値を使い、GET の全文を比較する。[S3 の完了 API](https://docs.aws.amazon.com/AmazonS3/latest/API/API_CompleteMultipartUpload.html) · [S3 の中断 API](https://docs.aws.amazon.com/AmazonS3/latest/API/API_AbortMultipartUpload.html)

ローカル HTTP で完了要求が到着したあとに中断を入れた。部品をすぐ公開する故障は2手目、中断後の完了が公開する故障は6手目で検出した。中断済みの要求が残る間に新しい ID に部品を逆順で送り、旧要求の拒否後に新しい ID の本文が部品番号順で公開されることを確認した。既存オブジェクトの置き換えでも、新しい部品がそろった時点では旧本文を読めた。

正常版と二つの故障を参照評価器・明示検査器・rprob・TLC 1.8.0 で照合し、SAT でも12ステップの範囲で区別した。部品の送信は中断前に完了している。実 AWS の問い合わせ、進行中の部品送信、ETag 照合、サイズ制約、HTTP 200 に埋め込まれた最終エラーは別の検査範囲とする。[モデル](../../examples/model-patterns/object-store/multipart.ideal) · [HTTP の照合試験](../../tests/model-patterns/multipart.test.ts)

## マルチパート完了応答の途中経過と確定結果を分ける

完了要求を送った状態から、HTTP 200 のヘッダーを受け取る操作、サーバーが結果を確定して XML を送信する操作、クライアントが本文を読み終える操作を分ける。応答が成功 XML なら成功、エラー XML なら拒否を観測する。本文の途中で切れた場合は、同じ観測で公開済みと未公開の両方に到達できるので、クライアントには `Unknown` を返す。GET は公開されたオブジェクトを読む独立した観測とした。[AWS の完了 API](https://docs.aws.amazon.com/AmazonS3/latest/API/API_CompleteMultipartUpload.html)

ローカル HTTP でヘッダーと空白を先に本当に送ってから、成功 XML、エラー XML、XML の途中でのソケット切断を試した。ヘッダーで成功を返す故障は1手目、エラーを成功扱いする故障と切断を拒否に変換する故障は3手目で検出した。切断だけを受け取ったクライアントは、GET で新旧どちらのオブジェクトを読める実行でも `Unknown` を返した。試験は固定の XML を識別するローカル実装を使う。実 AWS や AWS SDK のパーサーはこの試験の対象外。

正常版と各故障について、参照評価器・明示検査器・rprob・TLC 1.8.0 の判定を照合した。SAT でも5ステップの範囲で一致した。次は同じキーに別の更新が入る場合に、GET だけで元の処理を確定してよい条件を調べる。[モデル](../../examples/model-patterns/object-store/multipart-response.ideal) · [HTTP の照合試験](../../tests/model-patterns/multipart-response.test.ts)

## 同じキーへの上書きと元の完了を分ける

失った完了応答の後に別操作が同じキーを同じ本文で上書きできるモデルを作る。現在の版、保存した版集合、クライアントが直近で読んだ版、確認に使った版を別にする。現在または履歴で元の操作 ID を持つ版を読んだ場合だけ、元の完了を確定する。履歴に一致がなければ `Unknown` のまま。モデルは版の削除や失効がない有限範囲を扱う。S3 の最新読み取りと特定版の読み取りを対応する観測として参照し、ローカル HTTP では版 ID と試験用の操作 ID をヘッダーに載せる。[S3 の読み取り API](https://docs.aws.amazon.com/AmazonS3/latest/API/API_GetObject.html) · [S3 の版一覧 API](https://docs.aws.amazon.com/AmazonS3/latest/API/API_ListObjectVersions.html)

元の操作が版を残した経路と、残さなかった経路で、上書き後の GET の本文・版 ID・操作 ID は一致した。履歴を版指定で読み直した結果、元の操作の版がある場合だけ `Confirmed` に進んだ。本文一致を成功とみなす故障と、別の最新操作を理由に拒否を確定する故障は同じ3手目で差が出た。参照評価器・明示検査器・rprob・TLC 1.8.0 と、6ステップまでの SAT でも対応する正常版と故障版を区別した。

区別不能な二経路は、今回は二つの到達条件と実行記録の比較で示した。次は観測の等価性と内部結果の違いを同じ検査に記述する案を比較する。ローカル HTTP の版一覧は一括応答で、実 AWS のページングや版の失効は検証範囲外。[モデル](../../examples/model-patterns/object-store/multipart-reconcile.ideal) · [実行試験](../../tests/model-patterns/multipart-reconcile.test.ts)

## 二つの実行から同じ観測を返す組を探す

同じ操作を `run: Run` で添字付けし、独立した二実行を一つのモデルに入れた。元のバージョン集合全体に追加の添字を与える代わりに、今回の観測に必要な「元の版が存在するか」を `stored: set Run` に写す。比較には各実行で最後に読んだ版、確認に使った版、履歴走査の有無を使う。比較点は各々の最後の観測であり、二実行のステップを同期させる必要はない。

内部の完了結果が異なっていても、最新版だけなら同じ観測になる組が最短6手で見つかった。両側で履歴を読んで結果が分かれる組は最短8手。両側で履歴を読み、内部結果が違うのに最新版と確認結果が一致する組は、参照評価器・明示検査器・rprob の完了した探索で到達不能だった。SAT は10ステップ内で同じ判定。状態予算を1にした経路生成は `unknown` を返した。履歴を読むだけで無条件に確認済みとする対照では、履歴まで一致する組が8手で到達可能になった。TLC 1.8.0 でも正常版と対照の到達性を照合した。

二実行の操作列を `run` ごとに分け、単独の仕様とローカル HTTP の二つの独立した実行で再生した。履歴を読む前の観測列は一致し、履歴を読んだ後は元の操作を保存した側だけが確定した。範囲は1キー・各実行で完了と別操作が各1回・履歴版の削除なし。別モデルに移すときに同じ操作を添字付けし直す必要があるので、次は単独モデルの到達状態から同じ観測を返す組を直接探す方法と比較する。[二実行のモデル](../../examples/model-patterns/object-store/multipart-observation-pair.ideal) · [実行試験](../../tests/model-patterns/multipart-reconcile.test.ts)

## 単一モデルから観測が一致する二経路を導出する

観測時点は既存の `reachable` 条件で指定し、等しいべき状態フィールドと異なるべき状態フィールドを JSON の `observe` と `distinguish` で指定する。今回の CLI 試作に専用の文法は足さない。同じ設定内で幅優先探索し、観測値ごとに最初に到達した状態を保持する。同じ観測で内部値が異なる状態が来たら、両方の操作列を復元する。完了時は合計手数の最小の組を返し、探索が終わる前に組が見つかった場合は `complete: false` にする。

マルチパートの単独モデルから、最新版を読んだ時点で観測が同じ各3手の経路を導出し、二つのローカル HTTP 実行で従来の二実行モデルと同じ観測を得た。履歴走査後に結果と確認版まで観測すると組は到達不能で、最新版だけを観測すると各4手の組が見つかった。状態予算1では `unknown` を返した。この例で探索が完了する最小の予算は単独モデルで23、二実行モデルで326。予算には設定と初期候補の確認も含む。

比較するのは指定した時点の状態であり、途中で返った観測の列は次の題材にする。今の指定はトップレベルの状態フィールドと同じ設定に限る。設定をまたいだ同値性や、式で計算した観測は別の指定が必要になる。[CLI の回帰試験](../idealis-check/tests/witness.rs) · [HTTP の照合試験](../../tests/model-patterns/multipart-reconcile.test.ts)

## 最終観測と途中の観測列を別々に比較する

`observation-pair` の `comparison: "history"` で、初期状態と各操作直後の観測がすべて等しい二経路を探す。操作名や引数は異なってよい。状態ペアを幅優先で探索し、同じ観測を返す遷移の組だけを進める。到達した状態ペアでは以降の選択が同じなので、過去の観測列は探索キーに持たない。最短経路は親のリンクから復元する。設定・初期候補・操作引数・遷移ペアの比較を予算に数え、未完了を到達不能と区別する。

一時通知を必ず表示する設定では、配信ありと配信なしの最終表示は一致し、途中の通知だけが異なった。両側の履歴が一致する組は到達不能だった。通知を省ける設定では、配信件数が異なっても履歴全体が一致する各2手の経路を得た。単独モデルから導出した両組を独立したローカル HTTP 実行で再生した。初期観測だけで成立する組、予算切れ、範囲外への遷移、明示的な待機による自己ループも試した。

今回は一操作につき一つの観測を比較し、二経路の手数は等しい。内部リトライを観測から外す場合は、異なる手数でも同じ外部イベント列を扱う必要がある。[通知モデル](../../examples/model-patterns/subscriptions/notice-history.ideal) · [CLI の試験](../idealis-check/tests/witness.rs) · [HTTP の試験](../../tests/model-patterns/notice-history.test.ts)

## 内部操作を省いた公開観測列を比較する

`observation-pair` の履歴比較に `silent: ["retry"]` を指定する。初期観測を合わせ、公開操作は両側で進めて観測値を比べる。内部操作は片側だけ進め、その直後は観測を追加しない。内部操作で変わった値は後の公開操作の結果に反映される。経路の復元には内部操作も含める。観測の有無を変える指定は操作名単位とし、既存のモデル文法を使う。

片側の移動の費用は1、両側の公開操作を同時に進める費用は2とする。優先度付きキューで合計手数の小さい順に探索する。公開手だけで各3手の候補と、公開操作1回に内部操作3回を足した計5手の候補を用意し、後者を選ぶことを確認した。内部操作の自己ループは、すでに到達した状態ペアを再び探索しない。予算切れは未確定として返す。

HTTP の例では、リトライを省いた2手とリトライありの3手から同じ開始・完了通知を得た。すべての操作を観測に含めた版や、完了時にリトライを公開するモデルでは組が見つからなかった。ランタイムでリトライ通知を追加した対照は、公開通知列が実際に異なった。[モデル](../../examples/model-patterns/subscriptions/retry-observation.ideal) · [CLI の試験](../idealis-check/tests/witness.rs) · [HTTP の試験](../../tests/model-patterns/retry-observation.test.ts)

## 操作の引数と前後状態から公開イベントを選ぶ

JSON の `emit` に操作名、イベント名、任意の `when` を記述する。条件式は操作指定付きの遷移と同じ型と前後状態で評価する。成立時は名前と後状態の観測フィールドを比較し、成立しない場合は内部操作として片側だけ進める。条件を省いた規則は常に公開する。文法を試す段階なので、規則をモデル宣言として足さず、参照探索への入力に置いた。現在は一操作につき一規則で、同じ操作に `silent` と `emit` を重ねると入力エラーを返す。

リトライの例では一回目の一時障害は内部操作、二回目または致命的なエラーでは `exhausted` を公開する。条件は操作引数の `cause`、`before(attempts)`、`after(attempts)` を参照する。一回目の一時障害を挟んだ3手と、リトライなしの2手は同じ通知列になった。閾値に達した経路とリトライなしの組は到達不能で、規則を無効にすると到達可能になる。別の対照で、同じ観測フィールドを持つイベントにも名前が違えば一致しないことを確認した。

HTTP 試験では、最初の一時障害にも通知する故障で公開イベント列が変わった。この試験は状態と公開イベントを別々に照合した。モデルから導出したイベント列を実行比較へ渡す試作は次の題材にする。[モデル](../../examples/model-patterns/subscriptions/retry-threshold.ideal) · [CLI の試験](../idealis-check/tests/witness.rs) · [HTTP の試験](../../tests/model-patterns/retry-threshold.test.ts)

## 経路と一緒にモデルのイベント予測を返す

履歴の経路を復元するとき、各 `emit` が出した名前付きイベントを記録する。イベントには各経路の1始まりの操作番号、名前、後状態の観測フィールドを含める。匿名の状態観測はペアの探索には使うが、アプリの通知としては返さない。イベントの内容が同じでも、内部操作の数が違えば操作番号は異なる。イベントだけを再計算する処理は加えず、探索で照合した遷移から復元する。

TypeScript の `replayEvents` は通常の状態照合と同じ経路を実行し、操作を終えるたびに、そこまでのモデル予測と実測通知の累積列を突き合わせる。初期のイベント列は空。リトライなしと初回の一時障害を含む二経路に加え、致命的なエラーで閾値に達する経路と、二回の一時障害で閾値に達する経路を生成した。正常版は4経路とも一致した。余分な通知は2手目、通知漏れと射影値の誤りは3手目で検出した。いずれも状態は一致していた。

現在の実行アダプターは、その操作で観測する通知がそろってから戻ることを前提とする。操作の応答と通知の配信を独立に進める例は次の題材にする。[CLI の回帰試験](../idealis-check/tests/witness.rs) · [HTTP の試験](../../tests/model-patterns/retry-threshold.test.ts)

## HTTP 応答と通知の観測境界を分ける

要求を受け付ける `accept` の後、`reply` と `dispatch` を独立に実行できるようにする。`receive` は配信が始まってから実行する。通知を照合する操作は `emit` で `receive` に指定できるため、文法は追加しなかった。`RepliedWhilePending` の証拠経路は `accept → reply` の2手で、配信も受信確認も未実行だった。

実行側は作業の HTTP 202 と別接続の NDJSON を観測する。HTTP 応答と通知の受信が前後する二経路を生成し、どちらも実測と一致した。終了フレームだけを送った対照では、状態が一致したまま `receive` で通知の欠落を検出した。終了フレームを照合の境界にしたため、経過時間から通知の欠落を判定する必要がない。

`DeliveryProgress` は `dispatch` と `receive` の弱公平性のもとで、受付から受信確認まで進むことを検査する。idealis-check の明示探索と、生成した TLA+ を実行した TLC で成立した。公平性を外すと、どちらも受付後に進まない反例を返した。実行側の通知内容は `replayEvents` で照合する。[モデル](../../examples/model-patterns/subscriptions/delayed-notice.ideal) · [接続試験](../../tests/model-patterns/delayed-notice.test.ts)

## 終了フレームを同じ配信 ID で照合する

配信 ID ごとに `Pending`、`Delivered`、`Missing` を持たせる。受信接続が途切れた時点では結果を保持する。`finish` の終了 ID が接続時に指定した ID と一致したときだけ、その配信を確定する。他の配信への波及を操作単位の `transition` で検査できたので、構文は追加しなかった。試作は2件の配信 ID と、同時に1本の観測接続を扱う。

接続側の `readDelivery` は配信1件分の短い NDJSON 本文を読み切る。完全な終了行に同じ ID があり、同じ ID の通知もあれば到着、なければ欠落とする。TCP 切断、通知だけで終わる本文、終了行の途中で終わる本文、別 ID の終了行を観測した場合は未確定を返す。再接続では新しい本文を読み、切断された本文の断片は次の応答に継ぎ足さない。

モデルが生成した切断の経路をローカル HTTP で再生し、同じ ID の照合で到着を確定した。別 ID の通知しかない場合も、対象 ID の終了があれば欠落と判定する。最後の終了フレームを別の ID に変えた故障では、モデルが予測した確定結果に対して実測が未確定のままになる差分を8手目で検出した。[モデル](../../examples/model-patterns/subscriptions/delivery-reconnect.ideal) · [接続試験](../../tests/model-patterns/delivery-reconnect.test.ts)

## 同じ配信について複数の試行を照合する

配信 ID を共有する二つの接続を `Attempt` で区別し、各試行の確定前・確定後の観測結果を残す。最初に完全な応答を得た時点で、結果と試行 ID を確定する。後着した切断と同じ結果ではその判定を保持し、異なる確定結果が来た場合は判定を保持したまま矛盾を記録する。この試作は二経路が同じ配信の確定情報を返す契約を検査する。複製の観測版を別々に持つ契約では、どの版の応答が確定に使えるかを次に試す。

`readDelivery` は接続単位で読み取り、`settleDelivery` は同じ配信の読み取り結果を統合する。ローカル HTTP では先に到着を返す接続を両方向で試し、先に欠落を返す場合も含め、後着の切断・一致・矛盾を比較した。矛盾の条件は二つの含意で検査した。同じ条件が重複するため、同値を直接書く案をバックログに残した。[モデル](../../examples/model-patterns/subscriptions/delivery-race.ideal) · [接続試験](../../tests/model-patterns/delivery-race.test.ts)

参照評価器と明示探索では有限状態を全探索し、SAT では5手まで同じ判定を得た。後着した確定応答で結果と試行 ID を上書きする故障モデルでは、二つの接続を開き、先に到着、後から欠落を読む4手で `FirstCompleteAnswerSticks` に違反した。

## 配信結果の照合に観測版を使う

クライアントが要求時に下限版を指定する。完全な終了を観測しても、応答を作った版が下限より古ければ未確定を維持する。下限を満たした最初の完全な応答で観測版を固定し、同じ版で到着と欠落が観測されたときに矛盾を記録する。固定した版の判定は、新しい版の応答が来ても更新しない。最新版に追随する照合とは別の契約になる。

TypeScript では同じ NDJSON アダプターに、本文全体の観測版を表す `X-Delivery-Revision` を追加した。ローカル HTTP で、古い欠落が先着・後着する経路、同じ版が一致・矛盾する経路、固定した版より新しい応答が後着する経路の5ケースを照合した。版の下限を無視する故障は2手、異なる版を矛盾扱いする故障は4手で反例を得た。参照評価器と明示探索の判定が一致した。整数を含むこのモデルは SAT の対応範囲外だった。

`accepted.revision` は `accepted` の存在を確認しても、整数比較では `lone` として扱われる。範囲の条件は、単値の操作引数と下限を比較する `transition` に記述した。同名の引数 `revision` を置くと `accepted.revision` が関係結合として扱われ、型検査が失敗したため、操作引数を `version` に変えた。レコードのフィールドと操作引数の名前解決を次に検証する。[モデル](../../examples/model-patterns/subscriptions/delivery-revision.ideal) · [接続試験](../../tests/model-patterns/delivery-revision.test.ts)

## レコードのフィールドは左辺の型で解決する

`accepted.revision` の左辺が `Snapshot` のとき、ドットの右辺はそのレコードのフィールドを指す。同じ操作で、裸の `revision` は操作引数を指す。普通の関係結合は型に応じて従来どおり解決する。レコードへの二項関係からフィールドを射影するときは、各行のキーを保つ。フィールドの識別子を式全体の名前空間に入れると入力名を不自然に変える必要があったため、型検査の時点でフィールド参照を確定させ、評価器や生成器で名前を引き直す処理を外した。

IR では従来と同じ `Join` と `Name` の形で保存し、読み込み時の型検査で同じ参照に戻す。配信モデルは `finish(..., revision: Nat, outcome: Answer)` に戻した。参照評価器と生成した TLA+ の検査で、結合を含む `replica.copies.revision` の更新前後と同名の引数を照合した。TLC でもキーを保持する射影、更新前後のフィールド参照、配信モデルの版比較が成立した。配信モデルの IR 往復では検査結果と IR の両方が一致した。[値型の回帰試験](tests/values.rs) · [IR の回帰試験](../idealis-check/tests/ir.rs)

## 存在確認を不変条件と遷移の式で使う

高々一つと型から分かる値に `some` が成立した場合、その値を単値として扱う。操作のガードで使っていた仕組みを、順序付きの連言と含意の結論にも適用する。含意の前提で得た根拠は結論の範囲に留め、選言の一方からも根拠を持ち出さない。遷移では `some before(accepted)` と `some after(accepted)` を別々に扱う。既存の式を使えるため、新しい値の取り出し構文は追加しなかった。

配信モデルの下限条件を `some accepted implies accepted.revision >= minimum` に移した。これで現在保存されている値を直接検査できる。下限を無視する故障を入れると、版0の配信を保存する2手で不変条件に違反した。空の初期状態から値の保存と削除を繰り返す対照で、参照評価器、明示探索、TLC が更新前と更新後の比較で一致した。順序を逆にする、選言で存在を確かめる、前後で根拠を取り違える式は型検査で拒否した。[配信モデル](../../examples/model-patterns/subscriptions/delivery-revision.ideal) · [値型の回帰試験](tests/values.rs)

## 固定した配信版の再試行と保持期限を分ける

試験する HTTP エンドポイントでは、要求した版を保持していて一時的に読めない場合は 503 を返す。版の削除を知る経路は読み取り側の一時障害と独立しており、保持下限を下回る要求には 410 を返す。クライアントは再試行で同じ版を要求し、410 を観測した場合だけ `restart` で最新の版を取り直す。同じ版の完全な応答からだけ、通知の到着または欠落を確定する。

モデルの `probe` は固定版を変えず、`restart` が固定版を更新する。操作の分離と条件付き更新で表現できた。ローカル HTTP では版1から同じ版への再試行と、版1の削除後に版2を明示的に取得する経路を再生した。削除を503にすり替えた故障と、版の指定を無視して最新版を200で返した故障はどちらも4手目で検出した。後者の応答は `WrongRevision` と表示する。[モデル](../../examples/model-patterns/subscriptions/delivery-retention.ideal) · [接続試験](../../tests/model-patterns/delivery-retention.test.ts)

## 分割したモデルの診断を元ファイルに戻す

連結したソースの各断片に開始位置を記録し、検査エラーの位置を元ファイルの行と列へ戻す。構文エラーは字句またはパーサーが検出した位置を、宣言の型エラーは宣言の先頭を示す。モデル全体に関するエラーではモデル入力のパスを示す。位置の情報はソースを扱う間だけ保持する。IR とモデルの実行に使うデータには位置情報を追加しなかった。

日本語の定義を持つ断片と、別断片の構文・型エラーを使い、通常の検査と IR 生成が同じ元ファイルを報告することを確認した。`idealis-check --help` はコマンドと生成先を表示して正常終了する。[CLI の回帰試験](../idealis-check/tests/linked_projects.rs)

## 未確定の理由を検査結果に添える

`unknown` は探索結果として維持し、理由は `diagnostics` に添える。参照評価器はスコープを外れた深さと、探索が停止した理由を別に保持する。両方が分かった場合は両方を返す。明示探索の予算は検査器の返す理由を使い、対応しない検査器は `unsupported` で理由を示す。理由と判定は別の項目にする。明示探索に予算0を渡した場合は、探索を始めずに予算による未確定を返す。

回帰試験では探索上限、スコープ逸脱、両方が起きる場合、関係の列挙上限、SAT が整数を扱えない場合を比較した。パターン集を2万状態で再検査すると、前回未確定だった20モデルすべてに状態予算の理由が付いた。[操作到達性の試験](../idealis-check/tests/dead_code.rs) · [検査器の試験](../idealis-check/tests/registry.rs) · [レビュー](review.md)

## 用語と承認の再送を注文モデルで照合する

`entity Order` に用語定義を持たせ、`variant Payment` に金額付きの承認と理由付きの拒否を置いた。受注金額と計上回数は別の状態にし、支払い結果のタグが同じまま二重計上する故障を観測できるようにした。承認の再送は最初の承認と同じ操作として記述し、`DuplicateIsIdempotent` が前後の結果と回数を比較する。既存の構文で書けた。

用語集と TypeScript 型を同じモデルから生成し、承認・拒否の証拠経路をローカル HTTP で再生した。金額違いの承認は送信前に拒否し、二重計上は再送の3手目で検出した。明示探索と TLC で弱公平性付きの進行性が成立し、公平性を外すと止まり続ける経路が出た。Lean の命題は正常版の9状態で成立し、二重計上するモデルの状態を反例として返した。[再現手順](../../examples/model-patterns/checkout/README.md)

## 実行から採取した中間状態を ITF で再生する

配送の fixture で使っていた設定・操作・観測の3項目を、有限の注文記録にも使う。型付きモデルと実装がやり取りする JSON を運ぶため、レコードの内容は Idealis の表現に揃え、整数と未設定値だけに ITF 側の表現を割り当てた。再照合のメタデータに期待する初期状態と予定した操作列も保持する。実測した状態列だけを使って予定を復元すると、末尾が消えたときに短い正常記録として読めてしまう。

保存した正常版のファイルを読み直すと照合が成立した。再送で二重計上する故障の途中記録は、本来残っていた操作を含めて復元し、3手目の差分を再現した。正常版の末尾を欠いた記録と、フレームの順を逆にした記録はエラーになった。[再現手順](../../examples/model-patterns/checkout/README.md#itf-ファイルから再照合する)

## フィールド名をレコード型の内側に置く

入力金額の `Amount.units` と決済受領の `Receipt.units` を別の値型として定義する。左辺の型がフィールドの名前空間になるため、二つの型には同じ名前を使い、一つの型の中の重複は診断する。参照評価器は実際のレコード型からフィールド位置を選ぶ。IR の射影は従来の `Join` で表現し、読み込み時に型から再解決する。

フィールド位置が異なる二つの型と、フィールドと同名の状態関係を組み合わせた対照を、参照評価器と明示探索で照合した。注文・決済の例では IR 往復、再生成した TypeScript 型との HTTP 再生、境界ケース6組の生成を確認した。受領額だけを0にする故障では、注文額1の承認を行う2手で違反し、Lean も同じ食い違いを返した。[値型の回帰試験](tests/values.rs) · [注文と決済](../../examples/model-patterns/checkout/README.md)

## 更新前の式を局所名で参照する

`update` の先頭に `let name = 式` を置く。右辺は更新前の状態と先に宣言した束縛を参照し、更新中に同じ式を使いたい代入から名前で参照する。名前の範囲はその `update` に限る。型検査で式を展開する方式を採ったため、IR に実行時の局所変数を持たせる必要がない。展開の大きさと深さには既存の構文上限を適用する。

オフライン編集では、版の更新、受領応答、台帳の受領記録に使う次の版を一度記述する。保存・競合の応答もそれぞれ一箇所に置いた。変更前と展開後の IR がバイト単位で一致し、SQLite と HTTP を使う再送の試験が通った。入れ子の境界では、まだ定義していない名前、既存の状態名との衝突、操作の外からの参照、大量に展開される式を拒否することを確かめた。[編集の再送](../../examples/model-patterns/offline-merge/retry.ideal) · [値型の回帰試験](tests/values.rs) · [IR の回帰試験](../idealis-check/tests/ir.rs)

## 保存と配信の接続点を受領記録に置く

保存・配信・共有宣言の三つの断片を用意した。接続点は、要求 ID から保存した版を引く `receipt`。保存側の `commit` が書き、配信側の `send` が読む。接続を開く時点には受領記録がなくてもよい。配信の開始条件は接続の存在と、その要求の受領記録の存在を別々に検査する。

保存だけを読み込むプロジェクトで受領記録を検査し、合成したプロジェクトでは配信結果も検査した。配信が最新版を読む故障は4手、保存前に版0を返す故障は2手で不変条件に違反した。正常版の判定は参照評価器・明示探索・TLC で一致し、合成した IR の再読み込みも通った。HTTP と SQLite の実行試験では元の版の応答を再現し、保存前の応答と版のすり替えを検出した。

現在の分割形式は連結した名前空間を使うため、状態の名前と操作名が別ファイルで同じでも衝突する。接続点の読み取り・書き込みの分担は遷移と性質から確認できる。部品を別々に型検査してつなぐには、参照可能な名前と書き込み先を指定する境界が要る。[分割したモデルと再現手順](../../examples/model-patterns/offline-merge/handoff/README.md)

## 到達できない入力を操作の名前から調べる

既存の操作単位の判定は、到達済みの状態で少なくとも一つの引数の組についてガードが成立すれば到達可能を返す。引数を一組ずつ調べる場合は `dead-code --instances ACTION` で操作を選ぶ。既存の型とガードをそのまま使い、構文と IR の追加を避けた。出力では操作名と引数のオブジェクトを分ける。`kind` という引数があるモデルでも操作名を保てる。引数の値には生成型や証拠経路と同じ JSON 表現を使う。

対象を一操作に絞り、列挙は4,096組を上限とした。空のモデル、予算切れ、有限範囲を外れた探索では、観測していない組を到達不能と判定しない。注文・決済で承認操作全体が到達可能でも、金額0の入力だけは到達不能と判定できた。意図して拒否する入力も含むため、結果から操作や入力を削除する判断は仕様と突き合わせる。[CLI の仕様](../idealis-check/README.md#dead-behavior) · [回帰試験](../idealis-check/tests/dead_code.rs)

## 到達性一覧で固定された初期値を使う

`dead-code` は、証拠経路で使用していた固定初期値の抽出を使う。無条件の等式や空の関係から候補を一つに絞り、残った候補には多重度・値域・事実・初期条件をすべて適用する。選言に含まれる等式は絞り込みに使わない。到達性の有無を調べる用途と検査器間の資源比較で列挙方針を分け、rprob と比較する参照検査の予算は従来の数え方を使う。

編集再送の `submit` は従来20万状態で18組とも未確定だった。変更後は2千状態で18組を観測し、2万状態で探索が完了した。パターン集の95入力でも到達性を照合し、旧版で確定した判定と一致した。複数設定を許す選言の対照では、二つの設定の引数をそれぞれ到達可能、どちらにも含まれない引数を到達不能と判定した。[比較結果](review.md#到達性一覧で固定初期値を使った比較)

## コマンド JSON で kind 引数を区別する

`behavior choose(kind: Choice)` はモデルとして有効。証拠経路をフラットなコマンド JSON にすると、従来は `kind` 引数が操作名を上書きした。操作名は既存の `kind` に置き、同名の引数だけを `$kind` に写す。DSL の識別子は `$` を含まないため、別の引数と衝突しない。Schema・証拠経路・検証器・4言語の生成器が同じ変換を使う。到達性一覧は操作名と引数を別の項目に持つため、モデルの引数名をそのまま載せる。

`{"kind":"choose","$kind":"Second"}` を証拠経路から取得し、検証器と生成した Rust・TypeScript・Go・MoonBit のデコーダーに入力すると、操作名が `choose`、引数は `Second` になった。注文・決済モデルの4言語の生成結果は修正前後でバイト単位で一致した。[証拠経路の回帰試験](../idealis-check/tests/witness.rs) · [名前の変換](src/bindings.rs)

## 配信を再開したときは保存版と観測の世代を分ける

配信の版を固定したままでも、新しく開いた観測は別の世代になる。版の削除による再開では版を2へ進め、待機中に開き直す場合は版1を保つ。試行は接続した時点の世代を持つ。応答が届いたら試行の記録を片付け、現在の世代の試行だけが結果を確定できる。版を `Nat`、観測の世代を有限の `enum`、接続中の試行を `Attempt -> lone Generation` で書いた。操作の前状態を参照する `transition` で、旧試行の片付けと結果の維持を別々に検査できた。

版を更新したケースでは、旧接続の 503 を新接続の完了の前後に届けた。同じ版を開き直すケースでは、旧接続と新接続の両方が同じ通知を返す。最終結果は同じでも、旧通知で先に確定する実装は4手目で違反した。引き継ぎ後に旧 503 を採用する実装は6手目で違反した。どちらもローカル HTTP の各応答を既存の読み取り処理で解釈し、モデルから得た各操作後の状態と比較した。

参照評価器と明示探索は正常版の各判定で一致した。TLC 1.8.0 は安全性と組み込み制約を80状態で検査し、二つの再開状態への到達も確認した。旧 503 を採用するモデルと、同じ版の旧通知を採用するモデルはいずれも `LateAnswerCannotSettle` に違反した。試した範囲は再開1回まで。試行 ID を再利用しながら再開を繰り返す場合は、旧完了による新しい試行の削除も検査する必要がある。[配信モデル](../../examples/model-patterns/subscriptions/delivery-generation.ideal) · [HTTP の試験](../../tests/model-patterns/delivery-generation.test.ts)

## 公開 ID を再利用する接続の完了を個別に照合する

同じ版を読む二つの接続は、観測の世代と公開 ID まで一致することがある。接続ごとに `Ticket` を発行し、`Slot -> lone Ticket` に現在の接続、`Ticket -> lone Connection` に完了待ちの接続を置いた。完了時は自分の記録を消す。現在のスロットが自分のチケットを指すときだけ、スロットを解放して通知を公開する。再開と切り離しはスロットから参照を外し、完了待ちの接続は残す。

型名 `Connection` は値型であり、関係の右側にある全値の集合としては使えなかった。完了操作では `let slot = ticket.pending.slot` を更新前に束縛し、`pending - ticket -> ticket.pending` で一行を除いた。接続を保持するキーの検査には、チケットを量化して対応する行の存在を調べる。キー集合を直接得る表記を追加する場合の対照にできる。

正常版では、再開2回をまたぐ三つの接続と、同じ世代で張り直した接続を実際の HTTP で再生した。旧完了で公開 ID だけを見て片付けると6手目で新しい接続が消え、公開 ID と世代だけで公開すると5手目で旧通知を受理した。参照評価器の証拠経路と TLC も対応する遷移条件の違反を検出した。TLC は正常版を状態条件で2,904状態、遷移条件の付加情報を含めて4,922状態まで探索した。試行チケットは3個を使い切る設定で、完了後のチケット再発行は扱っていない。[接続のモデル](../../examples/model-patterns/subscriptions/delivery-slot-reuse.ideal) · [HTTP の試験](../../tests/model-patterns/delivery-slot-reuse.test.ts)

## 二項関係のキー集合を式として取り出す

`keys(pending)` は、二項関係に行がある左側の値を重複なしで返す。単項の集合や型の決まらない `none` は診断する。型の決まった関係が空のときは空集合になる。既存の `keys` という variant タグは従来どおり解決する。前後状態や代入の右辺から使え、IR には投影元の式を残す。

接続の再利用では、「完了を待つ接続のチケット」と「公開済みのチケット」が発行済みであることを `keys(pending) + Slot.published in issued` と書いた。以前は一方を存在条件で量化し、もう一方を join で得ていた。共通の有限 atom のモデルでは、一つのキーに二つの行があっても一つの値として扱い、空の関係でも同じ判定になることを、参照評価器・TLA+・Alloy・rprob の両ビット表現で確認した。レコードへの関係は参照評価器と TLA+ で照合した。[構文例](CHEATSHEET.md) · [接続再利用モデル](../../examples/model-patterns/subscriptions/delivery-slot-reuse.ideal)

idealis の検査器比較モデルでも、`no Second.received` を `Second not in keys(received)` に差し替えた試作を照合した。参照評価器と明示探索はともに3手で `OldResultsOnly` に到達し、SAT も到達を確認した。一つの版だけを検査する式には短い既存の表記を残し、複数のキー集合を比較する条件で `keys` を使った。[検査器比較モデル](../../spec/models/checker-comparison.model)

## 終了マーカーを受信してからチケットを再発行する

一つの FIFO で通知と終了マーカーを送る。仕事をキャンセルすると受信側の所有者を外すが、送信側は終了マーカーを送るまで旧通知を送れる。受信側は自分が読み進めて終了マーカーに達したときにチケットを解放する。チケット再発行の条件は、旧送信元が終了し、未受信の旧通知が残っていないこと。有限列では通知とマーカーを `variant` で区別し、`len(queued) > 0` の代わりに `some at(queued, 0)` を受信のガードに置いた。後者は更新にある `let frame = at(queued, 0)` を一つの値として検査する根拠にもなる。

実際の MessageChannel で、マーカーを送った直後に解放する故障を4手目、キューが空という理由でキャンセル時に解放する故障を2手目で検出した。送信時に解放して発行を続けると6手目に旧通知が新しい仕事へ届くことを、モデルの証拠経路と実行の両方で確認した。正常版で受信が進めばマーカーに達して解放されることは、`leads_to` に `weak receive` を置いて記述した。弱公平性を外すと受信せずに止まり続ける循環がある。

参照評価器と明示探索の安全性・到達性の判定は一致した。TLC 1.8.0 は正常版の安全性と進行性を57状態で検査し、故障と公平性なしの反例も検出した。範囲は一つの FIFO、二つの仕事、チケットの再発行1回。別の経路で終了が届く場合は、通知より先に終了が届く条件も扱う必要がある。[配信モデル](../../examples/model-patterns/subscriptions/delivery-ticket-drain.ideal) · [実行試験](../../tests/model-patterns/delivery-ticket-drain.test.ts)

## 別チャネルの終了通知には最終送信件数を載せる

制御用とデータ用の経路を分けると、制御の終了がデータより先に届く。各経路が FIFO でデータに重複・欠落がない設定で、送信元は最後に送った件数を制御メッセージに載せ、送信を停止する。受信側は制御メッセージを読み、データをその件数まで受信した後で `recycle` を実行する。終了通知の未受信と終了件数0は `lone Nat` の有無で区別した。比較の前に `some finalCount` を書くと、後続の `seen = finalCount` を単一値の比較として読める。

二つの MessageChannel で制御先着とデータ先着を再生し、終了件数2で1件だけ読んだ状態と、全データを読んで終了未受信の状態のどちらでも再発行を拒むことを確認した。制御だけで解放する故障は、モデルでは6手で解放条件を破り、8手で旧データを新しい仕事へ届けた。実行でも旧フレームが新しい所有者に届いた。故障版の探索は世代をまたいで余分に消費できるため、整数範囲を0..4に広げた。

正常版は参照評価器と明示探索で安全性・到達性の判定が一致し、TLC 1.8.0 は115状態を検査した。制御・データの受信と再発行に弱公平性を置いたとき解放まで進み、データ受信の公平性を外すと未受信のまま止まる。確認したのはデータに重複・欠落がない単一 FIFO と別の制御経路。データ経路にも終了マーカーを送る方式や、連番を使って欠落を検査する方式は比較候補に残した。[配信モデル](../../examples/model-patterns/subscriptions/delivery-ticket-watermark.ideal) · [接続試験](../../tests/model-patterns/delivery-ticket-watermark.test.ts)

## 受信件数と連番の欠落を分ける

配信が重複・欠落・順序逆転する場合、最終送信件数に対応する数だけ読み取っても、全連番を受け取ったとは限らない。二つの連番を `enum Position` とし、受信済みを `set Position`、再送要求を別の集合で保持した。終了通知を読んだ後に 欠けた連番を要求し、受信集合が `Position` と等しくなってからチケットを再発行する。到着回数は2で飽和させ、件数だけを見る故障との比較に使う。最後に受理した世代も保持し、再発行後に旧コピーが来ても新しい受信集合を変えないことを検査する。

二つの MessageChannel で、連番1の重複が連番2の欠落を隠す経路と、連番2が先着する経路を再生した。欠落した連番の再送でいずれも発行可能になる。件数だけで解放するモデルは4手、旧世代を受理するモデルは5手で違反した。実行でも前者は欠落を残したまま再発行し、後者は再発行後の受信集合に旧コピーを混ぜた。TLC 1.8.0 では正常版を状態条件で140状態、遷移条件の付加情報を含めて272状態まで検査した。[モデル](../../examples/model-patterns/subscriptions/delivery-ticket-gap.ideal) · [接続試験](../../tests/model-patterns/delivery-ticket-gap.test.ts)

再送によって受信操作が繰り返し有効になる。各引数組に強公平性を置いた正常版では TLC が140状態で再発行まで進むことを確認した。受信を弱公平性に変えると、再送しても取りこぼし続ける循環を TLC が返した。idealis-check の明示検査器は、この進行性に通常の work 予算を使い切って `unknown` を返した。正常版の安全性と到達性は参照評価器と明示探索で一致し、二つの到達経路は IR 経由でも同じだった。

## 公平性の繰り返し条件を循環上で直接照合する

再送のモデルは140状態だが、明示探索で強公平性と進行性を評価すると、時相式との積が約9.8万頂点まで増え、既定の5億 work で未確定になった。同じ辺の原子式の値をキャッシュする試作も予算内に収まらなかった。有限グラフの循環では、`[]<> P` はその循環に `P` を満たす辺があることを要求する。原子式一つまたは原子式二つの選言に限り、繰り返しの処理を独立した受理条件に置いた。別々の条件が循環内の異なる辺で成立する場合も受理する。

正常版は明示探索で140状態、179,271,411 work で成立した。受信を弱公平性にした対照は140状態、2,621,744 work で違反し、idealis-check の証拠経路を再生すると、再送の要求・再送・欠落を繰り返した。強弱の判定はいずれも TLC と一致した。作業量予算1では未確定を返す。構文、TLA+ 変換、適用した公平性の条件は同じ。[探索の実装](../rtlc/src/temporal.rs) · [配信モデルの回帰試験](../idealis-check/tests/witness.rs)

## 連続して読めた位置を再送ログの削除に使う

受信側は適用済みの連続位置と、その先で受信した位置を持つ。有限の位置を `enum Position`、後続関係を `next` とした。`reachableFrom(cursor.next, next)` で連続位置より後ろを得る。その補集合から初期位置を除き、保留集合を足すと、独立に追跡した受信済み集合と一致する。配信元は確認された連続位置までを削除し、別途、保持期限でも先頭を削除できる。まだ必要な位置が消えた場合は、固定の完全なスナップショットを設置する。

SQLite の正常版は、位置1と3を受け取っても確認位置を1に保つ。削除後に位置3を再受信しても保留は増えず、位置2を再送すると位置3まで適用できる。故障版が確認位置3を送ると4手目に食い違い、削除を続けると位置2を失った。保持期限で位置2が消えた経路では、別に保持したスナップショットを読んで復旧した。証拠経路の初期値と `validate` の状態で集合の並びが異なる場合があり、実行試験では集合として比較する項目を位置順にそろえている。

TLC 1.8.0 は正常版を状態条件で127状態、遷移条件では247状態まで検査した。最大位置を確認する故障は4手、穴を飛び越えてカーソルを進める故障は3手で違反した。試作は固定された三つのログ位置を扱う。版を取得してから設置するまでの新規追加は、この例で固定した条件を緩めたときの検査対象になる。[モデル](../../examples/model-patterns/subscriptions/replay-window.ideal) · [SQLite の試験](../../tests/model-patterns/replay-window.test.ts)

## 証拠経路と検証後の状態で集合の並びを揃える

状態の JSON では、集合の各要素をその JSON 表現で整列する。証拠経路と `validate` が共通に使う関係の出力へ整列を移した。二項関係では各キーの集合に適用し、`$sequence` に入った列や操作列は元の順序で出力する。順不同の集合も入力として受け付ける。

列挙を `Zeta | Alpha` の順に宣言したモデルで、設定と状態に含まれる単項・二項関係の集合が同じ並びになることを確認した。入れ子の列は `[Zeta, Alpha]` の順序を保ち、有限経路・時相の反例・`validate` の結果で共通のスナップショットを得た。再送ウィンドウの SQLite 試験では、モデル側の集合を並べ替える射影を削った。[回帰試験](../idealis-check/tests/witness.rs) · [SQLite の試験](../../tests/model-patterns/replay-window.test.ts)

## スナップショットを設置しても取得版より先の保留行を残す

スナップショットの取得後にも配信を受ける。設置では取得版から後ろの集合を `let suffix = reachableFrom(captured.next, next)` で束縛する。取得版までの行で適用状態を置き換え、保留集合と `suffix` の積集合を残す。取得時の版を使う条件と、後続の保留行を維持する条件を別々の `transition` にした。この例は欠落を検知した状態から始まり、一つの配信元と三つの位置を扱う。

SQLite の読み取りトランザクションを版2で開き、別接続で版3を追加してからログを切り詰めた。設置時の読み取りは版2までの行を返す。保留していた位置2はスナップショットに含まれるので捨て、位置3を設置後に適用できた。ソースの現在位置を使う故障ではカーソルが3でも位置3の内容がなく、保留をすべて消す故障では位置3を再取得できなかった。

TLC 1.8.0 は状態の条件を106状態、遷移の条件を185状態で検査した。現在位置を使う故障はモデルの最短3手、保留をすべて消す故障は4手で違反した。二つの到達経路の IR 往復でも操作列と状態は一致した。[配信モデル](../../examples/model-patterns/subscriptions/replay-window-snapshot.ideal) · [SQLite の接続試験](../../tests/model-patterns/replay-window-snapshot.test.ts)

## パーティションごとの取得位置で公開を判断する

注文と決済の取得位置を `Partition -> one Position` で持つ。`keys(captured) = Partition` は全パーティションの取得が揃ったことを表す。決済が先行する取得結果は拒否し、カーソルと保留集合を保持する。取得位置の組が因果関係を満たせば公開し、取得位置より後ろの保留行をパーティションごとに残す。モデルは2パーティション、位置0〜2、決済1件が注文の位置2に依存する場合に限定した。[モデル](../../examples/model-patterns/subscriptions/partition-snapshot.ideal)

保留行の条件は `all p: Partition` を使い一度書けた。現行の関係式で同じ条件を満たす二項関係を更新値として組み立てるには、注文と決済それぞれの接尾集合を求めて足した。パーティションが増えると更新箇所も増える。`let` の有効範囲は更新ブロックの先頭から末尾までで、条件による更新の枝の内側に置く試行は構文エラーになった。条件による行の選択と枝の局所束縛は、この例を対照に評価する。構文の追加は保留する。

参照評価器は取得位置が矛盾する状態に4手、両方に同じ数値の保留位置を持つ状態に6手で到達した。TLC でも両方への到達と、正常版の依存関係、取得位置、保留行の3条件を確認した。依存検査を省くモデルは5手、注文の位置を両パーティションに使うモデルは3手で対応する性質に違反した。SQLite の別実装に同種の故障を注入すると、取得結果を公開する手で照合が失敗した。[接続試験](../../tests/model-patterns/partition-snapshot.test.ts)

## 保留行をパーティションごとの取得位置と結合する

監査ログを独立した3つ目のパーティションに加えた。位置0〜2の直線を使い、`let later = next + next.next` を書くと、`buffered & captured.later` は取得済み位置より後ろにある保留行を全パーティション分まとめて残す。型は `Partition -> Position` と `Position -> Position` の結合で `Partition -> Position` になる。決済が注文に依存する規則は公開側で明示する。[モデル](../../examples/model-patterns/subscriptions/partition-snapshot.ideal)

3系統を列挙する式と結合式の両方で、各パーティションの保留行を検査する `PublishKeepsBufferedSuffix` が成立した。参照評価器の `witness` は2万状態以内で完了し、TLC 1.8.0 はどちらも同じ6,563の遷移検査用状態を調べた。結合式は ralloy でも `steps = 13` の有界範囲で成立した。`next` だけを使う故障は参照評価器で最短7手、TLC と ralloy でも検出した。SQLite では監査ログの位置2を保留したまま公開し、後から読み込んだ位置1と順に適用した。隣接位置だけ残す故障は公開時に差分になった。rprob は100万状態の予算で全問が未確定だった。[SQLite の照合](../../tests/model-patterns/partition-snapshot.test.ts)

既存の結合でパーティションの追加に対応できるので、この例では行選択用の構文を加えない。位置3を足して式を据え置く対照では、参照評価器が8手で位置3を落とした。位置の範囲も拡張する仕様には、関係全体の推移閉包か、行ごとに `reachableFrom` を使える表現を比較する価値がある。

## 有限の位置関係を推移閉包にする

`closure(edges)` は同じ有限 atom sort 上の二項関係を取り、1本以上の辺でつながる順序対を返す試作。開始点を含む従来の `reachableFrom(n, edges)` とは、`n + n.closure(edges)` で一致する。空関係は空のまま。自分自身への順序対を含めるのは循環で元に戻れる場合。既存の variant ケース `closure` があれば、その呼び出しは従来どおりコンストラクターとして読む。[直線と循環](../../fixtures/rmodel/relations/closure.model)

参照評価器は各開始点の後続集合からたどる。TLA+ では関係を自己結合して既知の経路長を倍にし、有限 atom 数で回数を決める。Alloy は正の長さの閉包 `^` を使う。rprob の疎な表現では中間結果として生じる順序対も既存の64組の上限に含める。IR は二項関係を返す式として往復できる。[検査器の照合](tests/engines.rs) · [IR の往復](../idealis-check/tests/ir.rs) · [rprob の差分テスト](../rprob/tests/reference.rs)

復旧例は位置を0〜3に広げ、`buffered & captured.closure(next)` で全パーティションの保留行を更新する。正常版では参照評価器と TLC が事後条件の成立を返し、TLC は17,658の遷移検査用状態を調べた。この復旧モデルでは ralloy が既定の作業予算、rprob が100万状態の予算で未確定を返した。2辺の結合に戻す故障は参照評価器で最短8手で違反し、TLC でも検出した。SQLite の照合では位置3を先に保留し、位置1と2を取得後に順次適用した。公開時に2辺より遠い行を落とす故障を注入すると、その公開操作で差分が出た。[復旧モデル](../../examples/model-patterns/subscriptions/partition-snapshot.ideal) · [実装照合](../../tests/model-patterns/partition-snapshot.test.ts)

## 不足する依存行をたどって復旧する

出荷から決済、決済から注文への依存を持つ。注文から出荷への辺を加えた設定も検査し、監査行は依存グラフから独立させる。固定した候補行の中で、`captured.closure(dependencies) - captured` が次に取得する行を決める。各取得で不足行はちょうど1件減る。未取得の前提行に保持期限切れがあれば試行を終え、一時切断で取得できる行がなくなった場合は再接続を待てる。取得済みの前提行はソース側の保持期限を過ぎても使える。別の取得点への切り替えと、接続がいつ復旧するかはモデル化していない。[復旧モデル](../../examples/model-patterns/subscriptions/partition-repair.ideal)

参照評価器は4つの到達条件と7つの安全性・遷移条件を2万状態の予算で判定した。TLC 1.8.0 も同じ判定で、状態の検査では各1,216状態、遷移の検査では各2,432状態を探索した。直接依存だけを計画する故障と全行を取得する故障は各1手、期限切れを再接続待ちとして扱う故障は2手で参照評価器が検出し、TLC でも違反した。独立した SQLite の再帰クエリで同種の故障を公開前の計画時に検出した。[接続試験](../../tests/model-patterns/partition-repair.test.ts)

`let` で依存グラフと不足行に名前を付けられるのは現在の更新ブロックまで。計画と複数の性質では同じグラフ式を書く。合成した依存グラフを `rel` と `fact` で表す対照は、同じ2万状態で計画の性質が予算切れになった。構成候補や状態を追加せずに使える、名前付きの導出式を検討する。計画と検査で同じ式を参照できる場合も、どの行が必要かを手書きした到達条件と SQLite の照合を残す。

## 名前を付けた導出式を更新と検査で共有する

`derive dependencies = forward + (OrderRow -> backedge)` と `derive missing = captured.closure(dependencies) - captured` をモデル直下に置いた。定義は先に宣言した導出式を参照できる。自分自身や後続の定義を参照すると型エラーにする。モデルのほかの宣言と名前を共有し、引数・量化・局所束縛による名前の隠蔽は既存の規則どおり拒否する。右辺を単一時点の式として検査し、`before(missing)` と `after(missing)` はそれぞれの時点の状態を読む。状態を読む式を `fact` に展開すると、状態変数の使用として拒否する。[モデル](../../examples/model-patterns/subscriptions/partition-repair.ideal) · [型検査の試験](tests/behavior.rs)

型検査で展開するので、IR や状態の JSON に名前は残らない。操作用の入力スキーマや検査器に新しい式を追加せず、既存の式として扱う。展開にノード数と深さの上限を適用する。インラインで書いた小モデルと同じ IR になることを回帰試験にした。復旧モデルを3断片に分け、宣言順に連結する project も単一ファイルと同じ IR を生成した。[IR の試験](../idealis-check/tests/ir.rs)

復旧モデルでは取得で不足行が1件減る性質に `before(missing)` と `after(missing)` を使い、計画の完全性には独立した `reachableFrom` の式を残した。参照評価器と TLC は正常版の11問と、直接依存だけを計画する、全行を計画する、期限切れを再接続待ちとして扱う3故障で前の判定と一致した。SQLite の再生試験でも結果を維持した。CLI に別途渡す観測述語と、IR を直接読むアダプターからは導出式を名前で参照できない。[接続試験](../../tests/model-patterns/partition-repair.test.ts)

## 取得点と復旧試行を分けて遅延応答を照合する

取得点は `Checkpoint`、同じ行を読む各試行は `Attempt` で表す。取得点が期限切れなら新しい取得点に切り替える。新しい取得点の読み込みを待てなくなった場合は、取得点を維持して試行だけを進める。固定した2取得点・3試行・1論理行の範囲で、旧試行の応答は受信済みに加え、採用済みの応答や公開状態を変更しない。[モデル](../../examples/model-patterns/subscriptions/partition-restart.ideal)

`derive outstanding = keys(requested) - delivered` を再試行と受信の両ガードで使った。要求した取得点を保持する `requested` と、現在有効な試行 `active` は別々に更新する。性質では今の試行からの応答なら完了できることと、旧応答を受け取っても復旧が進まないことを前後で比較した。新しい文法は追加せずに書けた。

参照評価器と TLC 1.8.0 で正常版の6問が一致した。モデルの2つの故障では、行キーだけで照合すると最短4手、取得点だけで照合すると最短6手で旧応答を採用した。接続試験では試行ごとに MessageChannel に応答を積み、公開の前後に旧応答を受信した。故障版は新しい要求を出した後の旧応答の受信時に差分を返した。[接続試験](../../tests/model-patterns/partition-restart.test.ts)

`dead-code --instances receive` ではどの試行 ID でも受信操作が到達できる。正常版の二つの応答順を特定するために、旧応答と新応答が残った状態を `reachable` で宣言して、取得した経路に受信を足した。受信操作の引数と前後条件を指定して、成立する遷移の証拠経路を直接取得できると、この手順を短くできる。

## 条件を満たす一手までの証拠経路を取り出す

`idealis-check witness-step <model> <action> <predicate>` で操作の引数と前後状態を指定する。参照評価器で対象の操作に条件の否定を一時的な遷移性質として与え、その反例を条件に合う証拠経路に変換する。元のモデルと生成 IR は変更しない。探索が完了した場合は最短の経路になり、最後の操作が条件を満たす。初期状態なしは `empty`、完了して該当なしは `unreachable`、予算切れやスコープ逸脱で結論が出なければ `unknown`。[CLI の説明](../idealis-check/README.md#find-a-step-satisfying-a-predicate) · [回帰試験](../idealis-check/tests/witness.rs)

復旧の例では `receive` が同じ取得点の旧応答を受信しつつ採用しないことを `attempt = Second and before(active) = Third and some before(Third.requested) and unchanged(accepted)` で指定した。7手の経路を取得し、末尾の受信まで validator で照合した。MessageChannel の接続試験でも同じ入口から取得点が異なる場合と同じ場合の経路を得た。モデルから探索専用の `reachable` 2件を削除した。指定した条件の探索なので、操作の分岐全体を列挙する検査は今後の課題。[復旧モデル](../../examples/model-patterns/subscriptions/partition-restart.ideal) · [接続試験](../../tests/model-patterns/partition-restart.test.ts)

同じ入口で、Outbox の再起動後に同じ要求を再送する経路を5手、分割ファイルのロックモデルで作業者が2個目のロックを取る経路を2手で取得した。復旧例から生成した JSON IR に同じ条件を適用しても7手の経路を得た。[Outbox](../../examples/model-patterns/outbox/delivery.ideal) · [ロックモデル](../../examples/model-patterns/worker-locks/ordered.project.json)

## 再起動をまたぐ応答に永続世代を付ける

`AttemptKey` に永続世代とプロセス内の試行番号を持たせる。対象は2起動と1試行番号で、強制終了時にプロセス内の保留要求は失われ、ブローカー側の応答は残る。新プロセスは SQLite で世代を進めた後に要求を発行し、応答のキーが保留中のキーと一致した場合に採用する。試行番号は新旧とも同じ値を使う。親テストプロセスがブローカーを模し、旧子プロセスを実際に `SIGKILL` してから新しい子プロセスに旧応答を渡す。[モデル](../../examples/model-patterns/crash-recovery/recovery-epoch.ideal) · [接続試験](../../tests/model-patterns/recovery-epoch.test.ts)

`witness-step` が得た5手の経路を再生し、正常版では旧応答の後も新要求が保留され、その後の新応答で完了した。試行番号だけで照合する故障は5手目に旧応答を採用した。世代更新を省く故障は再起動時に差分となり、実装だけを続けると複合キー全体が再利用されて旧応答を採用した。参照評価器と TLC 1.8.0 は正常版の4条件で一致し、どちらの故障モデルも旧応答を採用する5手の違反を検出した。TLC の正常版では各10状態を探索した。

レコードを関係の右辺に置いてキー全体を比較する形で記述できた。レコード型を関係の左辺に置く試行は型エラーになった。今回の照会は `origin in broker.pending` という逆向きの join でも表せ、参照評価器では採用時の不変条件と旧応答を無視する遷移条件が成立した。新旧プロセスが同時に稼働する場合の公開権限は、別の試験に残す。

## 公開の権限をコミット時点で照合する

新旧の2プロセスを同時に動かす。旧プロセスの準備が完了した後に、新プロセスへ永続的な公開権限を移す。モデルの `prepare` はその時点で権限があることを確認し、`publish` は実行時の権限を再確認する。SQLite では所有者を確認する更新文と、確定結果を書き込む文を同じトランザクションで実行した。実験は1つの公開先と、各プロセスにつき公開1回の範囲。[モデル](../../examples/model-patterns/crash-recovery/recovery-publish.ideal) · [接続試験](../../tests/model-patterns/recovery-publish.test.ts)

`witness-step` を使い、引き継ぎ先が未公開の場合と公開後の場合で、旧プロセスがコミットしようとする経路を得た。正常版ではどちらも旧公開を拒否した。準備時の承認を使い回す故障は旧データを書き込み、公開拒否を成功として保存する故障はデータを保ったまま誤った応答を残した。どちらも旧プロセスの公開操作で差分になった。参照評価器と TLC 1.8.0 は正常版の5条件で一致し、TLC は各15状態を探索した。両故障モデルの違反は参照評価器で最短3手だった。idealis-check の明示検査と、8ステップの有界 SAT 検査でも正常版の判定が揃った。

公開データと応答は別々の状態として観測し、性質も分けた。準備済み集合、現在の所有者、各処理結果の関係を既存文法で書けた。公開は確定したのに応答を失った要求の再送は、別の試験で既存結果の照会と比較する。

## 引き継ぎ後の再送に確定済みの応答を返す

確定した要求は、要求 ID に対し入力と初回公開者を含む `Receipt` を永続化する。再送は確定済みの入力と照合し、同じなら元の `Stored(Receipt)` を返し、異なるなら `Conflict` を返す。まだ確定結果がない要求には現在の公開権限を求める。クライアントへの未送達を `loseReply` で表し、公開データと確定結果は保持する。2要求・2入力・2世代を使い、別の要求で公開内容が更新されても過去の応答が変わらないことを確かめた。[モデル](../../examples/model-patterns/crash-recovery/recovery-receipt.ideal)

二つの SQLite 接続で同じ永続データを使い、初回公開と確定結果を同じトランザクションで保存した。権限を先に照合して確定結果を返さない故障、世代ごとに確定結果を分けて二重に公開する故障、要求 ID だけを見て異なる入力にも成功を返す故障が、接続試験の4手目で差分になった。参照評価器は各故障を最短3手、4手、3手で検出し、TLC 1.8.0 でも対応する違反が出た。正常版の7条件は両者で成立し、TLC は各150状態を調べた。[接続試験](../../tests/model-patterns/recovery-receipt.test.ts)

確定結果を値型、直近の応答を variant にすると、公開データを上書きした故障と応答だけを誤った故障を別の条件で検査できた。観測アダプターで応答を手書きした際、コマンドと同じ `kind` を使うと初期状態で照合が失敗した。値の variant は生成スキーマに沿って `tag` と、ペイロードがある場合の `value` を使う。複数の応答が同時に届く場合と確定結果の保存先の移行は別の題材に残す。

## 確定応答の保存形式を移行する

旧表の整数コードを、発行時の情報を保持する JSON の `Receipt` に移す。初回のスナップショット以後にも旧表への書き込みを許し、追加分まで移して全レコードが一致した時点で読む表を切り替える。モデルでは `derive authoritative = if { phase = Current } then migrated else old` を操作と遷移検査に使った。`unchanged(authoritative)` で、切り替え前後に同じ要求 ID から同じ確定結果を読めることを検査する。範囲は2要求と、単一 SQLite 接続で順序を制御した移行操作。[モデル](../../examples/model-patterns/crash-recovery/receipt-migration.ideal)

旧表のスナップショット取得後に2件目が書かれた状態で、`witness-step` が得た5手の経路を再生した。正常版は切り替えを保留し、追いついた後の再送で2件とも初回の発行情報を返した。新規要求には新しい形式で応答した。早すぎる切り替えは5手目に差分となり、その後の再送で同じ要求が二重に実行された。変換時に発行情報を書き換える故障は、スナップショット復元で検出した。[SQLite の照合](../../tests/model-patterns/receipt-migration.test.ts)

正常版の5条件は参照評価器と TLC 1.8.0 で成立した。対応する故障モデルでは早すぎる切り替えを最短4手、発行情報の書き換えを最短3手で検出し、TLC でも同じ違反が出た。保存方式と公開する値を現在の関係式で分けて表現できた。旧プロトコルで送信済みの応答が切り替え後に到着する順序は、別の題材に残す。

## 遅延応答を送信時の形式で復号する

保存先の形式、今後の送信で使う形式、既に送ったフレームの形式を別の状態として扱った。フレームは `Frame { format, code }` を使い、同じビットが旧形式と新形式で異なる決定を表すケースを置いた。送信時に形式を固定し、受信側はフレームに含まれる形式を使う。既に確定した結果は保持し、後続の復号結果が違う場合は競合を記録する。範囲は1要求の2応答、2形式、2つの確定結果。[モデル](../../examples/model-patterns/crash-recovery/receipt-wire.ideal)

SQLite で整数から文字列へ保存形式を移し、実際に MessageChannel に積んだ2バイトのフレームを前後どちらの順でも受信した。現在の交渉形式を使う故障は、確定済みの結果と同じ旧応答を誤って競合扱いした。保存形式を使う故障は、移行後かつ交渉前に旧応答の結果を反転させた。正常版はどちらの順でも同じ意味の結果を得た。参照評価器と TLC 1.8.0 では正常版の4条件が成立し、TLC は各86状態を調べた。故障の最短反例はそれぞれ4手と3手だった。[接続試験](../../tests/model-patterns/receipt-wire.test.ts)

既存のレコードと関係で、保存形式と送信済みの形式を混同せずに書けた。`decode(encode(result)) = result` に相当する遷移性質を、受信側の確定結果と保存側の結果の等値で検査した。旧形式も継続して復号できる設定を使った。旧形式をいつ廃止できるかは、送信停止と受信済みの確認を含む別の条件として扱う。

## 送信停止と旧形式の受信完了を分ける

固定した2送信元が、旧形式と新形式でそれぞれ最大1件を送れるとした。制御、旧形式、新形式を独立した配送経路に置く。各送信元は旧形式の送信停止を通知し、それまでに送った旧応答が0件か1件かを報告する。受信側は両方の終了通知を受け、報告された旧応答をすべて復号した時点で旧デコーダーを廃止する。新形式の応答の復号は旧形式の読み切りと並行できる。[モデル](../../examples/model-patterns/crash-recovery/decoder-retirement.ideal)

MessageChannel で、片方の通知だけを受けた場合、両方の通知は揃ったが旧応答が未着の場合、先に届いた新応答を旧応答の受信と数える場合を再生した。どの故障でも廃止が早まり、遅れて届いた旧応答を失った。正常版では旧応答を保ち、旧形式の送信が0件なら通知だけで廃止できた。参照評価器と TLC 1.8.0 で正常版の4条件を確認し、故障モデルの最短反例は順に3手・6手・8手だった。[接続試験](../../tests/model-patterns/decoder-retirement.test.ts)

`derive waitingFor = promised - decodedLegacy` で、受信側が観測できる通知と復号から残件を求めた。安全性は、送信側の実際の送信・停止の状態を使って独立に検査する。参照評価器、rtlc、TLC は正常版を判定できた。idealis-check の SAT は Alloy 変換後の宣言数上限で `error` を返した。検査器の対応範囲として事前に理由を返す改善を台帳に残す。

## SAT の宣言数上限を検査前に報告する

idealis-check は Alloy に出すシグネチャ、フィールド、述語・アサーション、コマンドを数え、ralloy のパーサーと同じ上限を使う。列挙の各要素と `World` をシグネチャに含める。コマンド数には組み込みの `Declarations` を含め、変換対象外の遷移性質は含めない。宣言上限を超える SAT 検査は、種類・実数・上限を `unsupported` に返す。宣言が収まっていても型検査や探索に独自の制限があり、それぞれ既存の結果として返る。[境界試験](../idealis-check/tests/registry.rs)

デコーダー廃止モデルではフィールド9件に対して上限8件と報告し、参照・明示検査は成立を返した。グラフ公開の故障で `true` を使う版も再実行した。Bool を展開した17シグネチャに対して上限16件と報告し、参照・明示検査は4手の違反を返した。同じ故障を `phase = Checked` で表す版では SAT も違反を返した。四つの上限について、上限内外のモデルを生成して事前判定とパーサーの結果を照合した。64操作を論理和に展開した対照では宣言上限内でも型検査の深さに達し、別のエラーとして残った。[ralloy の上限](../ralloy/src/lib.rs) · [グラフ公開](../../examples/model-patterns/worker-transfer/graph-publication.ideal)

## 旧形式の廃止対象を登録単位で固定する

配送枠と登録を分ける。`begin` はその時点の登録を `cohort = Slot.live` で保持する。入れ替えは `live ++ (Primary -> Replacement)` で現在の配送枠だけを更新する。終了通知は通知が発行された登録のものとして受け取り、旧形式を使える登録の停止と未受信応答を待つ。新登録は新形式だけを使い、廃止条件に追加しない。2枠、3登録、旧形式を1登録につき最大1件とした。[モデル](../../examples/model-patterns/crash-recovery/decoder-membership.ideal)

現在の登録一覧に追従する故障は、旧登録の応答を残したまま廃止し、遅れて届いた応答を捨てた。切り離れた登録の終了通知を無視する故障では、通知を受け取っても記録が残らず、同じ経路を続けると旧応答の復号後も廃止できなかった。正常版は旧登録の応答を受け切り、新登録の旧形式終了通知が届かなくても廃止した。登録ごとの MessageChannel で両故障と正常版を照合した。[接続試験](../../tests/model-patterns/decoder-membership.test.ts)

参照評価器の固定初期値を使う証拠経路と TLC 1.8.0 で正常版の4条件が成立し、2故障の最短反例は順に7手と4手だった。通常の `--checker all --max-states 20000` では参照検査は初期候補の列挙で未確定、rtlc は成立を返した。SAT は前回追加した診断でフィールド11件に対して上限8件と報告した。

## 永続化した受信記録からデコーダー廃止を再開する

廃止の終了通知、適用済みの連番、廃止状態を SQLite に保存する。永続的な処理結果とその連番は同じトランザクションで書く。受領確認を送る予定だけはプロセス内に残り、強制終了すると失われる。ブローカーを模した親側には未確認のフレームが残る。この例は送信元1つ、連番2件、再起動1回を扱う。[モデル](../../examples/model-patterns/crash-recovery/decoder-recovery.ideal)

再起動直後に2件目が未適用なら、終了通知が復元されても廃止を保留し、適用後に廃止した。廃止して再起動した後に旧応答が再配送された場合は、旧ペイロードを解釈する前に配送メタデータの連番を照会し、既知の応答なら受領確認だけを再発行する。適用済み状態をメモリーだけで判定する故障は再起動後に二重適用し、先にペイロードを復号する故障は廃止後の既知の応答を捨てた。実際に受信側の子プロセスを `SIGKILL` し、SQLite の状態を読みながら照合した。[接続試験](../../tests/model-patterns/decoder-recovery.test.ts)

正常版の6条件は参照評価器と TLC 1.8.0 で成立した。故障は参照評価器で最短4手と5手、TLC でも違反した。状態を永続と揮発に分け、クラッシュ前後を既存の遷移性質で比較できた。配送メタデータの連番は送信元が持つ範囲で一意と仮定した。登録世代が変わって同じ連番を使う場合は次の題材に残す。

## 永続的な重複判定を登録と連番の組で行う

旧登録と新登録の両方で同じ連番を使う。復号前に読める配送メタデータの `registration -> sequence` を記録し、既知の組なら受領確認だけを再発行する。旧デコーダー廃止後でも同じ組を照会できる。新登録の初回配送には新形式で従来どおり処理を行い、受領確認も各組に対応付ける。範囲は2登録、各2連番、受信側の接続を1回開き直す場合。[モデル](../../examples/model-patterns/crash-recovery/decoder-identity.ideal)

SQLite の複合主キー `(registration, sequence)` で記録と処理結果を比較した。連番だけを照会する故障は、新登録の初回配送を重複と誤認して処理を抑止した。現在の登録を照会に使う故障は、廃止済みの旧デコーダーを必要とする応答として旧再配送を捨てた。正常版は旧再配送の後に同じ連番の新要求を適用し、両方に別々の受領確認を返した。参照評価器と TLC 1.8.0 で正常版の6条件が成立し、故障版の最短違反は3手と5手だった。[接続試験](../../tests/model-patterns/decoder-identity.test.ts)

`seen: Registration -> set Sequence` に永続キーを表せた一方、`#seen` は二項関係を数えられないため型エラーになった。現行の検査は `#(Old.seen) + #(New.seen)` を使う。登録数を増やすと項も増える。組の個数を直接求める案は、整数範囲と各検査器の対応を比較する課題に残す。

## 二項関係の組数を直接数える

`#seen` で順序対を数える。同じ連番でも登録が異なれば別の組で、同じ組を重ねても件数は増えない。参照評価器、TLA+、IR、rprob は既存の集合の個数評価を使う。適用件数を数値状態に保存するときは従来の `Int` スコープで検査する。範囲が0〜2の `Nat` に3組の個数を保存する対照は1手で `Scope` に違反した。[3登録の検査入力](../../fixtures/rmodel/relations/count-pairs.model)

Alloy は個数を表せる整数幅を選ぶ。組数の上界は関係の型の直積や集合演算から求め、上界が15を超える場合は対応外として返す。9組の対照は5ビット版で成立し、16組の対照は明示検査で成立しつつ Alloy では対応外になった。整数幅の制約は Alloy の対応判定に移したので、従来の単項集合でその制約を超えるモデルも参照評価器や TLA+ に渡せる。[検査器の照合](tests/engines.rs) · [rprob の差分試験](../rprob/tests/reference.rs) · [IR の試験](../idealis-check/tests/ir.rs)

再配送モデルの2行分の合計を `effects = #seen` に置き換えた。3登録に増やした対照では3行分の合計と一致した。再配送モデルの正常版の6条件と両故障の反例は、参照評価器と TLC 1.8.0 で従来と一致した。SQLite の接続試験でも、登録ごとに別の受領確認が返ることを確かめた。[再配送モデル](../../examples/model-patterns/crash-recovery/decoder-identity.ideal)

## 旧世代の受付終了と重複排除記録の削除を同時に確定する

旧世代の終了通知は、送信済みの応答がすべて適用されたことを保証しない。このモデルでは、旧世代の2連番を適用してから受付終了を確定する。SQLite では受付終了の記録と旧世代の重複排除記録の削除を同じトランザクションで実行する。削除後の旧再配送には期限切れを返す。新世代では同じ連番を引き続き使える。旧応答の履歴を返す契約は受付終了前までとした。[モデル](../../examples/model-patterns/crash-recovery/receipt-collection.ideal)

接続を開き直してから旧再配送と新世代の初回配送を与えた。削除だけを確定する故障は旧応答を二重適用し、受付終了を世代に関連付けない故障は新世代の初回配送を拒否した。終了通知だけで受付を閉じる故障は未適用の応答も拒否した。参照評価器と TLC 1.8.0 で正常版の6条件が成立し、3故障の最短反例は順に6手、6手、3手だった。[接続試験](../../tests/model-patterns/receipt-collection.test.ts)

`effects = #applied` は永続的な適用件数と異なる順序対の個数を比較する。削除できる重複排除用の `receipts` と、試験で観測する適用結果を分けたため、記録を削除した後でも二重適用を検出できる。開始時の2世代と各2連番に範囲を固定した。受付を終了した世代を連続した下限にまとめるときは、終了順が前後する場合を追加で検査する。

## 導出式の名前を外部の検索と観測に引き継ぐ

依存行の復旧では `missing` を更新と性質で共有できたが、同じ名前を `witness-step` が未定義として拒否した。リトライの通知も、閾値をモデル内の到達条件と外側の通知条件で繰り返していた。

型検査済みの導出名と式をモデルに保持し、IR の任意フィールド `derivations` に保存する。検査器へ渡る性質と更新では従来どおり式を展開し、状態候補は増やさない。公開通知の導出値には、単値・複数値・二項関係を同じ規則で表せる組の配列を選んだ。既存の状態フィールドの JSON 表現は生成型と共通。旧形式の IR は現行 CLI で読めるが、未知フィールドを拒否する旧版の読み手には、導出名を含む新しい JSON は送れない。[IR](../idealis-check/src/ir.rs) · [利用手順](../idealis-check/README.md#finding-a-pair-of-indistinguishable-snapshots)

復旧の `plan` はソースと生成 IR の両方で、不足ありに1手、不足なしに5手で到達した。リトライは `exhaustion` を到達条件と発火条件、`publicExhaustion` を通知に使った。正常な HTTP の通知列は一致し、余分な通知を2手、欠落と導出値の誤りを3手で検出した。導出値だけを変えた故障では同じ手の状態と既存の `phase` が一致した。[モデル](../../examples/model-patterns/subscriptions/retry-threshold.ideal) · [HTTP の照合](../../tests/model-patterns/retry-threshold.test.ts) · [IR とクエリの試験](../idealis-check/tests/witness.rs)

## 同じ保存と配信を名前空間とポートでつなぐ

分割ファイルを共有名前空間へ連結する方式では、同じ保存断片を二度使うと `head` が衝突した。東と西に同じ要求 ID を送る対照を作り、保存と配信をそれぞれ二度接続した。

試作では部品内の `@name` を選び、部品の宣言と参照を明示した。レコードのフィールド、操作の引数、用語の説明やコメントを一律に改名する方式は避けた。プロジェクトのマニフェストで名前空間と共有状態への接続を指定する。共有状態ごとに一つの書き込み元を認め、読み手と別インスタンスからの代入を型検査後に拒否する。初期条件は従来どおり論理式として扱い、公開操作の選択と読み取りの分離は今後の検討に残る。[接続定義](../../examples/model-patterns/offline-merge/two-stores/model.project.json)

東の版2と西の版1を観測する最短経路は5手だった。ソースと生成 IR で一致し、配信の不変条件は参照評価器と明示探索で成立した。独立した SQLite の照合は正常版で一致し、西が東を読む対照は5手目で期待1・実測2になった。共有先が同じ二つの書き込み権限、読み手の書き込み、整形後に位置がずれやすい構文エラーも回帰試験に入れた。[SQLite の照合](../../tests/model-patterns/two-stores.test.ts) · [回帰試験](../idealis-check/tests/linked_projects.rs)

## 構造値の型検査と候補の実体化を分ける

I/O のコールバックに入れ子の microtask を加えると、4種類・長さ4の有限列は341通りになり、空列から始まるモデルも型検査で64候補の上限に達した。列の長さ制約と値型の非再帰性は型検査で扱い、候補を並べる上限は各実行経路で判定する。

参照評価器は構築した値を長さと要素の型・範囲で照合する。自由な初期値や操作引数が必要なときにだけ対象型の候補を実体化する。実体化の上限は候補数と一候補あたりの最大構造サイズの積で16,384ノード。状態予算が尽きた場合と、列挙できる形を超えた場合は別の結果を返す。有限列または variant を含むモデルでは、明示検査の TLA+ 変換にも、値域全体を並べる型に限って実体化上限を適用する（#262）。[値域と上限](../idealis-syntax/src/structured.rs) · [CLI の診断](../idealis-check/README.md)

固定版は予算4で1手の証拠経路を確定し、同じ型の自由初期値版は予算4で未確定、700で全探索した。長さ2までのバッチ履歴は116,623通りだが、固定版は予算4で完了した。同じ履歴を自由に選ぶ対照は候補の実体化上限を報告した。4件の通常順序は参照評価器、明示探索、TLC で到達、入れ子の microtask を immediate の後に置く故障モデルでは到達不能。独立した Node.js の照合でも正常版は一致し、順序の故障を1手で検出した。[モデル](../../examples/model-patterns/node-event-loop/nested-io-batch.ideal) · [値域の回帰試験](tests/values.rs) · [Node.js の照合](../../tests/model-patterns/nested-io-batch.test.ts)

## 自由な初期値を候補の番号から生成する

保存した仕事の列と再試行回数をそのまま復旧するモデルを追加した。4種類・長さ4までの列と0〜7の回数を合わせて2,728候補ある。従来は型を宣言できても、自由な初期値を一括で展開する上限で参照探索が止まった。

参照探索は単項の `one`・`lone` の候補を番号で持ち、予算を計上した後、その番号の値だけ組み立てる。列は長さ順、レコードの項は右から桁を進め、variant は宣言順を使う。既存の列挙順と証拠経路の選択を揃えるためにこの順序を選んだ。候補全体のサイズと一候補の最大サイズは別に扱う。一括状態生成と操作引数は従来の実体化上限を使う。

復旧モデルは状態予算4で未確定、9,000で全探索となり、4件を順に復元する経路を1手で取得した。ソースと IR の出力も一致した。空列に置き換えるモデルは1手で不変条件に違反する。経路から選んだチェックポイントを SQLite に保存し、開き直して位置順に読むと一致し、仕事名順に読むと列だけが違った。[復旧モデル](../../examples/model-patterns/crash-recovery/restored-queue.ideal) · [Rust の試験](tests/values.rs) · [SQLite の試験](../../tests/model-patterns/restored-queue.test.ts)

## 指定された状態と操作を候補列挙なしで検証する

保存キューの2,728通りの初期値から証拠経路を選べるようになった時点で、その初期値を `validate` に渡すと一括列挙上限で拒否された。操作引数が116,623通りある入れ子の履歴でも、同じ拒否を確認した。

JSON の形式を照合した後、宣言された型から入力の値だけを作る。関係は組へ変換して、キーと値の範囲、多重度、重複を確認する。ガードと遷移条件は同じ引数を使って参照評価する。探索と直接検証で更新式の評価を共有し、候補列挙を使う検査器の上限は各経路で扱う。[直接検証の実装](../idealis-semantics/src/reference/input.rs) · [公開入口](../idealis-check/README.md#validate-before-running-a-command)

保存キューの証拠経路は共通の再生処理で通り、SQLite を開き直して位置順で復元すると一致した。仕事名で並べ替える対照は1手目の列で不一致になった。長さ超過、初期条件の違反、二項関係の重複、操作付き遷移条件の違反も拒否した。[SQLite 試験](../../tests/model-patterns/restored-queue.test.ts) · [入力の回帰試験](../idealis-check/tests/validation.rs)

## 大きな操作引数を試行予算の中で生成する

補充するバッチの履歴は、341通りのバッチを二つまで並べるため116,623通りになる。指定された引数の検証はできたが、参照探索では一括実体化の上限で、どの引数が有効になるか調べられなかった。

初期値と同じ番号付けで操作引数を一組ずつ生成する。状態とは別の試行予算を設け、値を構築する前に一組を計上する。ガードが偽の組も計上する。既定は200万組で、有限の `witness`、`witness-step`、`dead-code` から変更できる。引数一覧の一括出力と明示探索の TLA+ 変換は従来の対応範囲を使う。[CLI](../idealis-check/README.md) · [参照探索](../idealis-semantics/src/reference.rs)

状態予算4の補充モデルで、引数予算1,369では未確定だった。1,370で1手の証拠経路が得られ、探索全体は未確定のまま。233,246で全探索となり、ソースと JSON IR の結果が一致した。履歴を逆に更新する故障モデルは遷移条件に1手で違反した。独立した SQLite の照合でも正常版は一致し、逆順で読み出すと1手目で差が出た。[モデル](../../examples/model-patterns/crash-recovery/refill-queue.ideal) · [Rust の試験](tests/values.rs) · [実行試験](../../tests/model-patterns/refill-queue.test.ts)

## 引数に依存しない先頭のガードを一度だけ評価する

補充モデルは空のキューでのみ操作を受理する。従来の参照探索は、補充後にも116,623通りの引数を構築して同じガードで拒否していた。

ガードの先頭から論理積を左からたどり、操作引数を読みうる最初の式で分ける。先頭部分は状態ごとに一度だけ評価する。偽の状態では引数を生成しない。残りの式の順序と短絡評価を保つ。後ろの式は、先に評価する式で任意値の存在を確かめている場合があるため、この順序を選んだ。通常の参照探索と観測履歴の探索で同じ判定を使う。[ガード評価](../idealis-semantics/src/reference/guards.rs)

状態予算4で、全探索に必要な引数予算は233,246から116,623になった。116,622では未確定で、引数を読む式を先頭に置いた対照は116,623で未完了、233,246で完了した。ソースと生成 IR で同じ経路を得た。逆順に更新する故障は1手で遷移条件に違反した。空の任意値を読む前の検査と、無効な操作の全引数が到達不能になることも回帰試験で確認した。[補充モデル](../../examples/model-patterns/crash-recovery/refill-queue.ideal) · [回帰試験](tests/values.rs)

## 順不同の受付終了を連続した境界へまとめる

世代2が先に閉じた場合、世代1には未適用のフレームが残る。連続して閉じた範囲の末尾を `frontier`、先に閉じた世代を `earlyClosed` に置いた。有限の世代順を `next` で定義し、境界より先にある世代を `reachableFrom` で求め、残りの範囲と `earlyClosed` の和を `expired` とした。これを受理の判定と圧縮前後の性質で共有する。圧縮は直後の世代を境界に移し、`unchanged(expired)` で受付可否が変わらないことを検査する。受付終了を確定するときに終了通知の記録も消すため、連続部分の受付判定は一つの境界に収まる。

SQLite では圧縮に伴う境界の更新と個別記録の削除を同じトランザクションで行った。世代2を先に閉じた状態で開き直しても再送は拒否され、世代1の残りは受理された。世代1を閉じてから境界は二度の圧縮で世代2まで進み、世代3は受理できた。最大世代まで飛ぶ故障は6手目で境界がずれ、世代1の未適用フレームも拒否した。個別の終了記録を無視する故障は8手目で世代2を二重適用した。[モデル](../../examples/model-patterns/crash-recovery/receipt-frontier.ideal) · [SQLite 試験](../../tests/model-patterns/receipt-frontier.test.ts)

参照評価器と TLC で正常版の9性質が成立し、2つの故障モデルはそれぞれ5手で検出した。TLC の通常不変条件では1,940状態を探索した。今回の順序は連続した3世代を固定した。チェックポイントを別のレプリカから復元する場合の受付境界は別途モデル化する。

## 受付境界と適用履歴を同じチェックポイントから復旧する

別レプリカの復旧を、過去と現在の二つのチェックポイントを読み取れる転送元と、旧状態から始まる転送先としてモデル化した。境界と適用・受領の台帳は別の操作で届く。モデルでは版から各内容を引ける関係を固定し、SQLite では転送先の各ステージに版と内容を保存する。復旧時に必要な版はステージと別の制御情報に置く。

公開条件を、両方の版が要求版に一致し、受付境界を後退させず、転送先で既に適用した項目をすべて含むこととした。最後の条件は一度公開したあとで処理したフレームを、同じ版名の再復旧から守る。境界・台帳・受付開始は一つのトランザクションで更新する。公開に失敗した再復旧は、既存のデータを保持したまま受付を停止する。[モデル](../../examples/model-patterns/crash-recovery/receipt-checkpoint.ideal)

SQLite では版の混在を3手目で検出した。境界だけを移した故障は未移行の適用結果に対する再送を拒否し、台帳だけを移した故障は旧フレームを二重適用した。同じ版から再復旧して後着の効果を消す故障も検出した。正常版では旧フレームを拒否し、移行した新世代の受領記録は重複として返し、未適用の新世代は受理した。[実行試験](../../tests/model-patterns/receipt-checkpoint.test.ts)

参照評価器と TLC で正常版の7性質を確認した。故障モデルは、境界のみ・台帳のみ・版の混在・ローカル効果の巻き戻しをそれぞれ3手、4手、3手、8手で検出した。チェックポイントは同じ系統にある固定の二版とし、同じ版に異なる内容が入るケースは扱っていない。

## 復旧を中断して検証済みのローカル状態から受付を再開する

受付境界と台帳を同時に公開するときに検証した版を `localRevision` に記録する。復旧を始めて停止しても版は残る。中断では候補を両方破棄し、最後に検証した版、閉じた受付境界、必要な適用結果、現時点の受領記録を `verifiedLocal` で確認する。中断前の判定と中断後の受付状態を比較し、台帳や証拠が変わらないことを遷移条件に書いた。初回の不完全な転送先は候補を破棄しても停止を保つ。

SQLite では、転送元の接続を閉じて復旧を中断した。転送先の版と検証済みの適用結果は公開時に保存してあり、現在のローカル台帳と照合して再開できた。開き直しても旧世代の再送は期限切れ、後着の適用済みフレームは重複として返り、効果の件数は4を保った。初回から受付を開く故障は以前に適用された仕事を受け入れた。中断時に候補の受領記録をコピーする故障では、後着フレームの再送で効果が5件になった。[モデル](../../examples/model-patterns/crash-recovery/receipt-checkpoint.ideal) · [SQLite 試験](../../tests/model-patterns/receipt-checkpoint.test.ts)

参照評価器と TLC で正常版の9性質を確認した。未検証の受付を開く故障モデルは1手、候補の受領記録をコピーする故障モデルは7手で検出した。両方の候補が復旧試行ごとに明示的に破棄される操作を対象とし、中断済みの試行から遅れて届く応答の識別は次の題材に残した。

## 同じ版を取り直す復旧で応答の試行を照合する

一つのチェックポイントを取り直しても、境界と台帳は新しい試行が発行した要求から揃える。モデルは送受信を `Attempt -> set Part` に、ステージを `Part -> lone Offer` に置き、`Offer` は試行 ID と版を持つ。中断はステージを空にする。未着の要求は残るので、後着を受け取った事実を記録できる。受信時に現行試行と要求版を検査し、公開時は二つの部品が同じ試行と版で揃うことを `staged = Part -> expected` で書いた。

MessageChannel で旧応答を運び、SQLite を開き直した後のステージを照合した。旧境界が来ても現行の境界を保ち、旧台帳では公開せず、現行の台帳が来てから公開した。現行試行でも版の違う応答は候補から外れる。旧境界の到着で現行の候補を消す故障は10手目で検出し、後から現行台帳が来ても公開できなかった。旧台帳を現行試行で受け取ったことにする故障は11手目で検出し、現行台帳が届く前に公開された。[モデル](../../examples/model-patterns/crash-recovery/receipt-restore-attempt.ideal) · [実行試験](../../tests/model-patterns/receipt-restore-attempt.test.ts)

参照評価器と TLC で正常版の5性質を確認した。故障モデルでは、旧台帳の採用による早期公開、現行候補の削除、版の照合漏れをそれぞれ8手、7手、3手で検出した。対象は固定の二試行と、転送する部品の来歴および公開時点。プロセス再起動後の ID 割り当てとチェックポイント本文の整合性は隣接する題材に残る。

## 復旧試行 ID のコミットと外部送信を分ける

同じ版を取り直すとき、試行 ID はプロセスの寿命を越えて一意である必要がある。モデルでは `reserve`、`commit`、`send` を別操作にした。永続カウンターは `high`、発行済みの ID は外部に保持される `issued` として扱う。予約の候補はプロセス停止で消える。コミット済みの番号は、外部に送る前に停止しても消費済みとした。

SQLite の子プロセスを実際に SIGKILL した。コミット前の停止では ID 1 を再利用でき、コミット後・外部送信前の停止では ID 2 に進んだ。外部送信後に停止した場合は古い ID 1 の応答を無視し、新しい ID 2 の応答を受理した。先に送信する故障では外部に残った ID 1 とロールバック後の ID 1 が衝突した。揮発カウンターでもプロセスを入れ替えると同じ衝突が起きた。[モデル](../../examples/model-patterns/crash-recovery/receipt-restore-allocation.ideal) · [実行試験](../../tests/model-patterns/receipt-restore-allocation.test.ts)

参照評価器と TLC で正常版の7性質を確認した。早期送信の故障モデルは1手、揮発カウンターによる旧応答の誤受理は9手で検出した。対象は一つの SQLite ファイルを使う一つの現行プロセス、同じ版、最大3の番号。複数プロセスによる同時割り当ては次の題材に残した。

## 文法と利用経路を見直す区切り

`behavior`、`guard`、`update` と操作ごとの `transition` を次の試作でも使う。自動保存の正常応答と旧版応答を同じ操作の前後条件で調べられた。一方、関係の単値を確認する `some` の順序を間違えると診断が操作の先頭を指した。ここでは演算子やガードの意味を変える判断を保留し、式の位置と候補値の説明を先に改善する。

部品の文法を決める前に、共有ポートを経由する読み書き、部品単体での型検査、生成する API の公開範囲を次の対照にする。現在の二重配置で宣言外の読み取りが通ることを確認した。書き込み権限を検査する既存の東西の例と合わせて使う。[再現と次の判定条件](review.md#今回の区切り)

## 部品が読める状態を接続定義で検査する

東西の配信部品で西側の `@receipt` を `eastReceipt` に置き換えると、修正前は配信の不変条件まで正常と判定した。同じ式が誤った読み取り先を使っていたため、型が一致するだけで接続の誤りが埋もれた。部品が読める状態は自身の変数と manifest で接続した変数にした。読み書きポートからの読み取りと、プロジェクト側からの観測を許す。設定の型や静的な関係は引き続き部品で共有する。

検査では型が確定した状態参照を宣言ごとに集める。プロジェクトの導出式を経由して読んだ状態も追跡でき、同名のレコードフィールドは状態として数えない。東西の正常版の証拠経路は5手で、西の配信が東を読む対照は検査前に宣言位置を報告する。部品単体の型検査と生成 API の公開範囲は次の課題。[東西のモデル](../../examples/model-patterns/offline-merge/two-stores/README.md) · [接続の回帰試験](../idealis-check/tests/linked_projects.rs)

## CI で期待した判定を指定する

自動保存の「完了で版が変わらない」を使い、性質が成立する版、性質を反転した違反版、初期条件が矛盾する版、スコープを出る版を照合した。従来の検査は4版とも終了コード0で、判定は JSON にあった。単一の問いに `--expect` を指定すると、確定した判定の一致・不一致・未確定を終了コードで区別できる。通常の JSON を証拠として保持する。

経路を得た到達・違反は有界探索でも採用できる。成立と到達不能には完全探索を要求する。Mutex では SAT の「1人まで保持」は有界なので未確定になり、二つのロックの保持には到達経路があるので期待判定を満たした。[自動保存](../../fixtures/rcheck/autosave.model) · [CLI の回帰試験](../idealis-check/tests/expectations.rs)

## 検査の合格条件をモデルの性質から分ける

図書館の `RenCanBorrow` は SAT の上限が1状態なら未発見、2状態なら到達する。蔵書と会員の範囲も、貸出の規則も同じ。モデルには性質と有限スコープを置き、トレース長と予算は実行時に渡す。仕様の `claim` は性質名と期待判定で参照する。成立には完全な探索、到達には再生できる経路を要求する。[設計と SAT・TLC の照合](../../docs/language-architecture.md#一つのモデルから検査を組み合わせる)

## 配信の ACK 要求と受理を分ける

consumer はタイムラインへの反映後に、投稿と配信試行を指定して ACK を要求する。Queue は要求が配信中の組と一致したときに受理する。要求と受理が別の操作なので、初回の要求が再配信の後まで残る状態を検査できる。Queue 側の配信 ID の照合を外した対照では、古い要求で別の配信を ACK する反例が出た。[配信モデルと照合テスト](../../examples/model-patterns/worker-microblog/README.md)

## 完了前に有効な操作がなくなる状態を照会する

ロック順序のモデルでは、待っているロックがすべて取得済みで、解放できる worker もいないことを `reachable Deadlocked` に書いていた。ガードの条件を複写せずに同じ状態を見つけるため、参照探索で操作の全引数のガードを検査し、どの呼び出しも有効にならない状態を `idealis-check deadlock` で取得する。完了の定義はモデルの `reachable BothFinished` を `--unless` で指定する。既存の `Deadlocked` は CLI との比較および TLA+ 変換の対照に使う。

同じ取得順では完了まで6手で、未完了の停止は到達不能。逆順では各 worker が一つずつ取得する2手で循環待ちになり、この経路を実スレッドで再生した。状態を更新しない操作もガードが成立すれば有効。更新のスコープ逸脱、多重度違反、予算切れがある場合は、既に得た経路と全探索での到達不能を区別する。[取得順のモデル](../../examples/model-patterns/worker-locks/locks.ideal) · [CLI の回帰試験](../idealis-check/tests/deadlock.rs) · [実スレッドでの照合](../../tests/model-patterns/concurrency.test.ts)

## 条件付き更新の分岐への経路を照会する

パーティション公開では一つの `if` が位置、保留行、判定をまとめて更新する。型付きモデルでは代入ごとに条件式へ展開されるため、ソースの条件付き更新群を一つとして追跡する位置情報をパーサーに残した。探索では実際の操作中に使う条件を、入れ子なら外側で選ばれた枝も含めて評価する。条件を別途書き写す必要はない。省略した `else` も判定する。

`publish` の成功・拒否には4手と6手で到達し、両経路を SQLite で再生した。依存関係を無視する故障は拒否側の最後で実測が承認になった。別の対照では、外側が真のときだけ選べる内側でその否定を要求し、内側の真の枝だけ到達不能と判定した。元のファイルでの位置を報告する範囲は、条件付き更新群を持つソースとリンク済みプロジェクト。[パーティションのモデル](../../examples/model-patterns/subscriptions/partition-snapshot.ideal) · [CLI 試験](../idealis-check/tests/branches.rs) · [SQLite の照合](../../tests/model-patterns/partition-snapshot.test.ts)

## 数値比較で存在確認が足りない箇所を指す

自動保存では、各タブの保存版が `lone Nat` なので `some tab.pending` を数値比較より先に置く。逆順にした対照では `behavior` の先頭の14行目1列を指していた。比較する値のソース位置を型検査まで持たせると、`tab.pending` の15行目11列を指せる。型検査後の式と IR からはその位置情報を取り除く。

高々一値だと分かる場合は `some` で存在を確認するよう案内する。全タブの版を投影すると複数の値を持てるため、複数値の可能性を報告する。同じ比較を二つの論理和の枝に置く部品の対照では、存在を確認していない方だけを、元ファイルの5行目11列で指した。[自動保存](../../fixtures/rcheck/autosave.model) · [CLI の回帰試験](../idealis-check/tests/numeric_diagnostics.rs)

## 完全な検査用モデルから公開操作の型を生成する

東西のストアをつなぐ例では、保存を外部から呼び出し、配信は実装の内部で進む。manifest の `exports` に接続後の操作名を書き、`generate ... --public` で公開するコマンドを選ぶ。公開用生成物は Rust・TypeScript・Go・MoonBit の実装インターフェースとデコーダー、JSON Schema に反映する。スナップショットの型は完全モデルと共通。通常の生成・検査・再生は配信を含む操作を使う。

Go・Rust・TypeScript・MoonBit の利用側で公開された保存を受理し、内部の配信を拒否した。Go と MoonBit は空の公開リストの生成物も型検査した。完全モデルは東西への配信を含む5手の経路を引き続き返し、SQLite で再生する。部品単体の入出力型を検査する仕組みは別の課題。[接続例](../../examples/model-patterns/offline-merge/two-stores/README.md) · [回帰試験](../idealis-check/tests/public_bindings.rs)

## 部品のポートを宣言し、接続前に型検査する

保存と配信をホストの状態から切り離して読み書きを検査するため、`.component.json` で本体・共有型・ポートを宣言するモデルを結びつけた。ポートの型と多重度は通常の `var` と同じ文法で書き、読み書きを部品側で決める。ホスト側は接続先だけを書き、部品と同じ型断片を読み込む。各部品の有限スコープは単体の型検査に使い、リンク後はプロジェクトのスコープで検査する。

保存と配信は `Request -> lone Nat` を共用し、それぞれ単体で型検査できる。接続先を `Request -> one Nat` に替える対照、名前だけ同じ列挙型を別ファイルに置く対照、読み取りポートに代入する対照を拒否した。リンク後の正常版は両ストアへの配信を含む5手で到達し、SQLite の実装で観測できる。[部品と接続の例](../../examples/model-patterns/offline-merge/two-stores/README.md) · [型検査の回帰試験](../idealis-check/tests/components.rs)

## 保存した状態の ITF を CLI で再照合する

注文の観測を別の環境で読み返せるように、既存の有限 ITF プロファイルを CLI から使えるようにした。記録内のモデル名はラベルとして保持し、再照合時にモデルを明示する。入力の設定と初期状態を検査し、観測を採った範囲まで一つの検査セッションを進める。途中で違いが見つかればその操作と両方の値を返し、末尾まで一致しても予定した観測が欠けていればエラーを返す。

注文の HTTP 試験から得た記録は、既存の TypeScript と同じ ITF に変換できた。別ディレクトリから再照合して、二重計上の故障は3手目の期待1・実測2を返した。大きな整数の往復と、列の順序を入れ替える対照も検査した。この入口は生成された状態型で照合する。環境別の観測変換はアダプター側に置く。[注文の照合](../../tests/model-patterns/checkout.test.ts) · [CLI の回帰試験](../idealis-check/tests/itf_replay.rs)

## 接続パターンとモデルを配布物から使う

履歴・I/O・nextTick・オブジェクトストアのアダプターを `@mizchi/idealis/patterns` で提供する。既定モデルはビルド時に例のソースから同梱し、パッケージの位置から解決する。利用者は自分の環境と `idealis-check` の実行ファイルを渡す。比較する項目は各アダプターが決める。

tarball を別プロジェクトにインストールし、履歴、ファイル I/O、nextTick の一致を確認した。オブジェクトストアは S3 互換のローカル対照で、上書き後の期待値 `V2` と実測値 `V1` の差を2手目で検出した。保存した ITF をストアへ接続せずに読み返すと、同じ差分を取得できた。[使い方](../../docs/model-patterns.md) · [配布物の試験](../../tests/package/pattern-consumer.mts)

## 旧 IR と、検査器が宣言する範囲を照合する

初期の Pkl アダプターが出力した銀行の IR v1 を固定した。現在のモデルソースと、残高の非負と残高3への到達を同じ検査器で比較した。到達経路は入金1手で一致し、IR 側の操作を現在のソースに再生しても同じ残高になった。将来の IR が未知のフィールドや式を含んでも、最初に互換性のない版を報告する。v1 のフィールド・式・型は従来の規則で検査する。

Rust ホストは `check_with` に検査器を渡せる。外部登録を模擬し、対応外、予算切れ、宣言と異なる探索範囲を区別した。初期状態だけを含む探索の到達不能は1手目の経路と両立し、1手目も含む探索の到達不能は同じ経路と食い違う。比較には各検査器が報告した範囲を使う。[固定入力](../../fixtures/rcheck/ir-compat/README.md) · [検査器登録の回帰試験](../idealis-check/tests/checker_registry.rs)

## 別プロセスの検査器と有限の証拠を交換する

`checker-request` は JSON IR、問いと予算を一つの要求にまとめる。別プロセスは要求 ID と判定を返し、到達と違反には設定・初期状態・操作列・最終状態を添える。`checker-verify` は同じ要求への応答か確認し、操作を参照評価器で再生して最後の状態または遷移が指定した問いを満たすか調べる。完全探索の成否や予算切れは検査器の報告として残す。

画面を開閉するモデルを Python の探索器に渡し、1手の到達を再生できた。状態予算1では `unknown` を返した。銀行の IR では、無効な操作、別要求の ID、食い違う最終状態と有界範囲を越えた経路を拒否した。時相の循環や探索全体の証明は、別の証拠形式が必要になる。[通信手順](../idealis-check/README.md#exchange-evidence-with-an-external-checker) · [CLI 回帰試験](../idealis-check/tests/external_checker.rs)

## 操作・分岐の診断を優先して文法を見直す

今の試作では、操作、ガード、同時更新と性質を表す語彙を維持する。123入力の486操作は全て到達した。更新グループの284分岐には10個の到達不能があった。モデルを読むときに既存の条件で意図を表せる例でも、その分岐の除外を確かめるには別のコマンドが要る。次は分岐と条件の診断をモデル全体で引けるか、仕様のIDと結び付けられるかを試す。

JSON IR は更新グループの条件を展開して保持し、`branches` が使う分岐の構造・位置は保持しない。診断を外部に渡す設計では、既存の有限経路の交換を保ちながら、位置情報を任意で添える案を先に評価する。人の初見での読み書きは、別途モデルを渡さず自然言語の課題から測る。[確認手順と優先順](review.md#今回の区切り)

### モデル全体を一度の探索で点検する

`idealis-check coverage` は全操作と更新グループの両腕を同じ探索・予算で調べる。ソースとプロジェクトからは元ファイルの位置と再生用の経路を返す。JSON IR では操作の結果を返し、分岐は `unsupported` とする。代入式の条件式と引数インスタンスは今回の集計範囲に含めず、報告の `excluded` に出す。構文や IR のバージョンは増やさなかった。

前回と同じ123入力・状態上限2万で、全操作を `dead-code`、全更新グループの結果と経路を操作別の `branches` と比較した。486操作と284分岐の判定および分岐の経路が一致し、113入力が終了コード0、到達不能の分岐を持つ10入力が終了コード1になった。初期状態なし、宣言違反、予算切れ、IR での分岐診断は個別の対照で確認した。[使い方](../idealis-check/README.md#audit-reachability-across-a-model) · [回帰試験](../idealis-check/tests/coverage.rs)

idealis 自身の `spec/models` の7入力も同じ状態上限で全探索した。5入力の計18操作に到達し、残り2入力の `actions` は空だった。7入力に条件付き更新グループはなかった。[自己モデル](../../spec/models)

## 規則 ID とモデルの検査を相互に引く

Pkl の idealis-spec が持つ規則と `claim` を使い、`idealis-check traceability` で規則 ID からモデルの検査を、モデルパスと検査名から規則や節を引く。規則の本文を二重に持たず、レンダリング済み Markdown の位置が必要なら `--document` で現在の本文と照合する。モデル側の期待と実際の判定は既存の `witness` から取得する。文章と命題の意味の対応は idealis-spec のレビューで扱う。

受領済みの検査結果を上書きできるようにした人工故障では、2手で `ReceivedResultStays` が破れた。検査から `RMODEL-RECEIPT-IMMUTABILITY` に戻り、同じ経路を `validate` に渡すと最後の上書きを拒否した。本文だけ変えた Markdown、リンクなし、状態予算切れ、発送規則の節単位のリンクも確認した。[使い方](../idealis-check/README.md#follow-a-rule-to-its-checks-and-back) · [回帰試験](../idealis-check/tests/traceability.rs)

設計仕様の全21規則を Markdown と照合し、リンクを持つ11規則の40件が期待と一致した。40件を検査名から引き直して元の規則に戻れた。残る10規則は `unlinked` と報告された。[設計仕様](../../spec/rmodel-design.md)

## 部品の仮定・保証・到達条件を合成先で検査する

配信部品を東西のストアと独立した入力環境に接続した。`contract` は部品本体にある既存の性質を名前で参照する。`assumptions` は環境に課す条件、`guarantees` は合成後に確認する振る舞い、`exercises` は実際に起こせるべき入力と操作の到達条件。型付けは部品単体、振る舞いは `idealis-check contracts` で接続先の有限状態を探索して確認する。到達条件が未確定、または到達不能なら契約の成立には数えない。

ポートの型を保って保存部品に受領記録を消す動作を足すと、型検査は通り、2手で配信部品の安定性の仮定を破った。入力環境から発行操作を抜いた対照では、仮定と保証は成立したが配信の到達条件は成立しなかった。`publish → subscriber_send` を Node.js の `MessageChannel` に接続すると、正常版は一致し、古い版を返す対照は2手目で違った。合成先を独立の証明だけで置き換える手法は別途評価する。[接続例](../../examples/model-patterns/offline-merge/two-stores/README.md) · [モデルの照合試験](../idealis-check/tests/components.rs) · [実行時の照合試験](../../tests/model-patterns/two-stores.test.ts)

## 外部検査器の循環反例を参照評価器で検証する

外部検査器の応答に `loopStart` を加えると、`idealis-check witness` が出す形式の循環を交換できる。最後の操作は循環を閉じ、`null` は状態を変えない待機を表す。公平性の確認では実際の命令名から離れて、ワーカーが状態を変えられるかと、実際の状態対がその操作で作れるかを調べる。同じ状態対を作る別操作も公平性を満たしうる。進行性は引数を固定して調べ、`leads_to` の応答は発火した状態を含む未来で評価する。検証の作業予算切れは `verificationReason` を付けて報告する。[証拠形式](../idealis-check/README.md#exchange-evidence-with-an-external-checker) · [TLC 1.8.0 の公平性・進行性の定義](https://github.com/tlaplus/tlaplus/blob/v1.8.0/tlatools/org.lamport.tlatools/src/tlc2/tool/liveness/Liveness.java#L487-L515)

状態上限2万でパターン集の時相性質24件を調べ、違反が出た競合ワーカー2件とクラッシュ復旧1件の全経路を外部応答として再生できた。残る21件は組み込み検査器で成立した。競合ワーカーでは同じ循環を引数ごとの強公平性に使うと拒否する。TLC 1.8.0 も操作全体の強公平性と引数ごとの弱公平性で違反、引数ごとの強公平性では成立を返した。[競合ワーカー](../../examples/model-patterns/worker-fairness/competitive.ideal) · [回帰試験](../idealis-check/tests/external_checker.rs)

## IR と元ソースの分岐診断を一緒に配布する

更新グループは代入式の `if` に展開されるため、IR から元のグループや入れ子を一意に復元できない。`generate branch-map` は対象の代入とそこへ至る腕の選択、元のファイル・行・列を別の版付き JSON に記録する。型検査済み IR のダイジェストと分岐マップのダイジェストを確認してから既存の探索に渡す。同じソース版から二つのファイルを生成する。マップ単体でソースの由来や完全性を証明する仕組みは持たない。[分岐マップの手順](../idealis-check/README.md#carry-branch-diagnostics-alongside-the-ir)

パターン集の124入力で、ソース側と IR・分岐マップ側の `coverage` の出力を比較した。488操作、284分岐の判定・位置・到達経路が一致し、終了コードも114入力で0、10入力で1だった。名前空間のある分割モデルでは元ソースを削除してから再照合し、別 IR への取り違えと分岐一覧を編集したファイルを拒否した。[回帰試験](../idealis-check/tests/coverage.rs)

## 到達不能の期待を更新の腕に記録する

`then` または `else` の直後に `expect unreachable "理由"` を置く。受領記録の互換性モデルでは、二つの符号化を同じ応答として復号するため、応答の矛盾を記録する腕にこの期待を置いた。ガードは通常どおりに評価し、実際の到達性と期待との照合を `coverage` に返す。分岐位置と同様に理由を分岐マップで運ぶ。注記の有無で生成 IR がバイト単位で一致することも確認した。[モデル](../../examples/model-patterns/crash-recovery/receipt-wire.ideal) · [CLI の回帰試験](../idealis-check/tests/coverage.rs)

条件を反転すると、最後に `deliver` を実行する経路を返し、`expectation_mismatch` で終了する。空の初期状態や予算切れは未確定になる。パターン集124入力の284分岐では到達不能が10件あり、そのうちこの1件は期待と一致した。残る9件は注記せず従来どおり報告された。[判定の仕様](../idealis-check/README.md#audit-reachability-across-a-model)

## 共有カウンターの予約・コミット・発行を分ける

二つの復旧ワーカーが同じ永続カウンターから ID 1 を提案する。`reserve` はワーカーごとに提案を保持し、`commit` は現在の値との比較と割り当てを一つの更新にする。提案が古ければ破棄できる。`publish` は確定した割り当てを使う。操作内の `let` と条件付き更新で書き、操作の前後条件で古いコミットが永続値を変えないことを検査した。[競合モデル](../../examples/model-patterns/crash-recovery/receipt-restore-contention.ideal)

正常版は8手で競合した二人が ID 1 と 2 を発行する。Node.js の二つのワーカーを別々の SQLite 接続につなぎ、最短経路を順に再生した。条件付きの SQL 更新を無条件にすると4手目で両者が ID 1 を保存した。モデル側で比較を外した対照も、同じ4手で割り当ての一意性を破った。TLC 1.8.0 でも一意性と古いコミットの遷移条件を正常版と故障版で判定した。[実行試験](../../tests/model-patterns/receipt-restore-contention.test.ts) · [検査器比較](../idealis-check/tests/registry.rs)

状態上限2万で `witness` は経路を返した一方、変更前の通常の参照検査は固定済みの初期値の候補を数え直して `unknown` だった。通常の検査にも既存の固定値の束縛を適用すると、参照検査器と明示検査器で正常版の判定、8手の到達、4手の違反が揃った。以前の2パーティションの復旧例でも、同じ予算で全9問に判定が出た。[予算の数え方](../idealis-check/README.md#search-budgets-and-diagnostics) · [復旧モデル](../../examples/model-patterns/subscriptions/partition-snapshot.ideal)

## 同じ URL に戻ったときの訪問を整数集合で区別する

詳細画面を開き、一覧に移動し、ブラウザの戻る操作で同じ詳細 URL に着く。最初の要求と戻った後の要求が同時に保留されるため、`pending: set Nat` を使った。`union(pending, visitId)` と `difference(pending, visitId)` で訪問番号を出し入れし、`1 in pending` で旧要求の残存を読める。算術は従来の `+` と `-` を使う。IR は明示した演算だけを `set_union` と `set_difference` で運ぶ。数値コレクションとして今回試したのは有限スコープ内の単項集合。[再訪モデル](../../examples/model-patterns/browser/navigation-activation.ideal) · [IR 照合](../idealis-check/tests/ir.rs)

旧応答が届く前に新しい応答を表示する5手を求め、同じ経路を Chromium の履歴と Fetch で再生した。正常版の表示は3のまま、URL だけで照合する版は5手目で表示1に戻った。モデル上では旧応答が新しい応答より先に着く場合にも違反し、参照・明示検査器ともに最短4手だった。TLC 1.8.0 も正常版と故障版の表示の不変条件で一致し、ソースと生成 IR から取得した5手の経路も一致した。[Chromium の照合](../../tests/model-patterns/navigation-activation.test.ts)

## 条件に合うキーを選んで受領記録を一括削除する

`select(ticket: Ticket | ticket.issued < floor)` で、有限の個体型から条件を満たすキーの集合を作る。量化と同じ型・スコープ規則を使い、更新の右辺では選択条件も前状態で評価する。選んだ `expired` を使い `receipts - (expired -> expired.receipts)` と書くと、既存の値だけを使って該当行を消せる。キーだけで行を除く書き方は、別のモデルでも同じ式が繰り返されるか見て判断する。[モデル](../../examples/model-patterns/offline-merge/batch-retention.ideal) · [文法](CHEATSHEET.md)

SQLite の対照では2手目で古い2行だけを削除し、境界の行と新しい行を保ち、初めからない行も空のままだった。境界を含める版と最古の1行だけを消す版を同じ手で検出した。ソースと IR の経路は一致した。参照・明示検査器と TLC 1.8.0 の遷移判定も、正常版と二つの故障版で一致した。rprob は整数を含まないモデルで選択を照合し、組み込み SAT 検査器は集合内包を対応外と報告する。[SQLite の実行試験](../../tests/model-patterns/batch-retention.test.ts) · [検査器と IR の試験](../idealis-check/tests/ir.rs)

## 関係の行をキーだけで取り除く

一括削除の `receipts - (expired -> expired.receipts)` と、復旧境界の `receipts - (generation -> Sequence)` をそれぞれ `withoutKeys(receipts, expired)` と `withoutKeys(receipts, generation)` で書いた。二項関係と左側の型が合うキー集合を受け取り、そのキーで始まる組をすべて除く。削除対象を行の値から組み立てる必要がなくなる。rprob の疎な表現では、既存の組を行単位で落とすため、削除のための新しい順序対は割り当てない。[一括削除](../../examples/model-patterns/offline-merge/batch-retention.ideal) · [復旧境界](../../examples/model-patterns/crash-recovery/receipt-frontier.ideal)

両モデルの代表経路は、それぞれ2手と4手で、直積と差で書いた版・`withoutKeys` 版・その生成 IR で一致した。TLC 1.8.0 でも一括削除の遷移条件を確認した。値が同じ別の行、存在しないキー、複数値の行を含む有限モデルで参照・明示・SAT の判定を照合し、rprob の固定・疎表現では、可変のキー集合に対して直積と差との一致を検査した。[IR の回帰試験](../idealis-check/tests/ir.rs) · [rprob の差分試験](../rprob/tests/reference.rs)

## 遷移前に読んだキーを遷移後の関係に使う

スロットの取得条件では、取得前の候補が指すチケットについて、取得後にその読み手が取得者に含まれるかを確かめたい。インライン式でも書けるが、前状態の候補を比較と結合の両方で読む。チケット全体を量化すると、候補の等値を量化変数で表す必要がある。候補名を一度定義し、既存の前後状態の式と関係結合で書ける案を選んだ。

`transition` の先頭で `let candidate = before(reader.observed)` を束縛し、後続の式で `candidate.after(claimed)` と書く。更新に使っている `let` と同じく、型検査時に式へ展開する。束縛名を位相指定の中に置くと、展開先の位相が束縛元の読み取りを変えうるため、型エラーにする。前状態のキーと後状態の関係は位相指定の外で結合する。探索状態と IR の版は増えない。[チートシート](CHEATSHEET.md#性質の選び方)

リングの取得条件を、チケット全体の量化から候補の束縛へ書き換えた。候補が空のときの条件を `some candidate` で残した。参照・明示検査器は正常版の全探索で成立し、取得者を別の読み手に固定した故障版には2手の違反が出た。SAT は10ステップの範囲で同じ判定だった。小さな対照で、インライン式との IR の一致、IR 往復、位相指定の内側に置いた束縛名の拒否も確認した。[リングのモデル](../../examples/model-patterns/worker-deque/ring-reuse.ideal) · [回帰試験](../idealis-check/tests/ir.rs)

TLC 1.8.0 は二つの正常版で157状態を探索して成立し、二つの故障版で同じ遷移性質の違反を報告した。

## イベントの再送を入力として記述する

単一購読の EventSource モデルでは、連番の新着だけを入力にすると、確定操作でイベントを無視する分岐には到達しない。確定済みの最新 ID をサーバーが再送する操作を追加する案と、分岐を到達不能として記録する案を比較した。再送を独立した `behavior repeat()` にして、新着時の前後条件を保ちながら、同じ `commit` を通して二重適用の有無を調べた。[モデル](../../examples/model-patterns/stream-terminal/event-source.ideal)

Chromium に同じ ID と本文を二度送った。正常版の SQLite には処理済みの2件が残り、故障版は再送を3件目として記録した。参照・明示検査器の正常版は全探索で `RepeatedEventDoesNotReapply` が成立し、再適用を許す対照では5手で違反した。SAT はこの整数モデルを対応外として報告した。[Chromium の接続試験](../../tests/model-patterns/event-source.test.ts)

## 二つの条件の同値を一箇所で書く

配信競合では「完了した通知に到着と欠落の両方があるときに限り、矛盾がある」と書きたい。現在の二方向の `implies` は条件を二度記述する。式の等号は値や関係を比べるため、条件同士の等号に広げると読み方が増える。試作では `iff` を使い、`implies` より弱く結合する。括弧のない連鎖は拒否し、三つ以上の条件を比較するときは構造を明示する。型検査への入力は二方向の含意の論理積に展開する。展開後の IR と、矛盾の見逃し・誤検出を別々に調べる。[配信競合](../../examples/model-patterns/subscriptions/delivery-race.ideal)

`iff` 版と論理積を明示した版の IR は一致し、往復しても判定が揃った。二方向を別々に書いた元のモデルと比べても、正常版は参照・明示検査の全探索、SAT の5ステップ、TLC 1.8.0 で成立した。矛盾を見逃す対照は4手、片方の通知だけで矛盾を立てる対照は2手で参照・明示検査が違反を検出し、SAT と TLC も違反を返した。新しい識別子の予約語は `iff` 一語。パターン集と fixture の既存モデルにはこの識別子がなかった。[回帰試験](../idealis-check/tests/ir.rs)

## ブラウザ履歴の表示を導出式として照合する

認証付きの履歴では、現在の URL と認証状態だけから表示が決まる。操作ごとに表示を更新すると同じ条件が分散する。行先をキーとした関係に表示規則を書く案では、画面ごとの対応を列挙する必要がある。今回は既存の `derive` を使い、状態から求めた表示を実装の観測と照合する。照合側は名前を明示し、入力の状態とは別に遷移前後の導出値を受け取る設計にする。実際の DOM は独立して読み取る。[認証付き履歴](../../examples/model-patterns/auth-history/history.ideal)

表示の代入を全操作から削除し、`derive screen` の条件を共有した。ソースと生成した IR の両方で、未認証のまま Account に移る操作の前後に Home と SignIn が得られた。Chromium の通常版で戻る・進む・新規遷移が一致し、履歴移動だけ認証を省く故障では5手目の DOM が Account を表示した。導出式の名前と観測を ITF に保存し、ブラウザなしの再生でも同じ差分を得た。[CLI の回帰試験](../idealis-check/tests/validation.rs) · [Chromium の接続試験](../../tests/model-patterns/patterns.test.ts)

## 再利用バリアの到着と通過を分ける

再利用バリアでは、最後の到着が共有の世代を進める。待機中の各ワーカーが解放を観測し、自分の世代を進めるのは別の操作。共有の世代とワーカーごとの世代を列挙で表し、待機中の世代が共有の世代と同じ場合は `unchanged` で保持を要求した。終了までの進行性には、ワーカーごとの `arrive` と `tryPass` に弱公平性を置いた。[モデル](../../examples/model-patterns/worker-barrier/reuse.ideal)

正常版の安全性は参照・明示検査の全探索、SAT の9ステップ、TLC で成立した。世代を見ず一度でも解放済みなら通過できる対照は、参照・明示検査で5手の違反になり、SAT と TLC でも違反した。共有整数を使う実装では、最後の到着が世代を進めて到着数を戻す操作を CAS 一回で行う。二つの Node.js ワーカーで、探索が返した4手の後に第2ラウンドの通過を試すと、故障版だけが先に進んだ。[接続試験](../../tests/model-patterns/worker-barrier.test.ts)

両者が終わる性質は明示検査と TLC で成立した。公平性を外した対照と、遅い側の第2ラウンドへの到着を許さない対照では、どちらも進行性に違反した。後者では待機確認の操作を繰り返せるため、ガードの有効性を見る `idealis-check deadlock` は停止状態を報告しなかった。状態を変えられる操作がない場合を診断する候補としてバックログに記録した。[診断の違い](../idealis-check/README.md#find-a-state-with-no-enabled-operation)

## 待機確認だけができる停止状態を診断する

再利用バリアの対照では、待機確認を呼び出せるが共有状態も各ワーカーの状態も進まない。既存の `deadlock` はガードが一つでも有効なら停止と判定しない。今回は探索時に同じ状態を返す操作を除外する `--ignore-stutter` を試し、完了条件を除いた最短の経路で診断する。宣言違反や範囲外を生む有効な操作が残る状態は、そこで停止と断定せず、既存の診断を返す。状態が変化しながら循環する経路は時相検査で扱う。

遅い側の第2ラウンドへの到着を禁止した対照で、ソースと生成 IR は同じ5手の経路を返した。`validate` で5手を再生し、続けて速い側が待機確認をしても同じ状態になることを確かめた。正常版は8手ですべてのワーカーが通過し、`--unless EveryonePassed` を付けて全探索すると停止に到達しなかった。引数予算切れと範囲外・宣言違反に加え、毎回状態が変わる二状態の循環も対照にした。[回帰試験](../idealis-check/tests/deadlock.rs) · [CLI](../idealis-check/README.md#find-a-state-with-no-enabled-operation)

## rprob の探索で見つけた最短経路を取り出す

バリアの世代を誤る対照で rprob は違反の深さを返す。実行時にどのワーカーがどの世代を通ったかを調べるには操作と引数が要る。経路を求める場合だけ、既存の幅優先探索で新しく到達した状態の親と操作を保存する。値は rprob 自身のビット表現から復元し、`idealis-check` の検証で同じ経路を再生する。通常の探索は深さを返す経路を維持する。最短を主張する条件は探索完了とする。

固定・疎の両表現で、再利用バリアの5手の反例を参照評価器で再生した。検査器比較の自己モデルでは、受領した結果を異なる値で上書きする人工故障が `receiveA → receiveB` の2手で違反した。いずれもソースと生成した IR で rprob の応答が一致し、参照探索と最短深さが揃った。予算内で経路を見つけても残りの構成で短縮されうる場合は `complete: false` を返す。[回帰試験](../rprob/tests/witness.rs) · [自己モデル](../../spec/models/checker-comparison.model)

## 読み取りロックの昇格と読んだ版の再確認を分ける

二人が読み取りロックを持ったまま昇格を待つ場合と、読み取りロックを手放して書き込みを待つ場合を比べる。手放す方式では先に昇格した作業者が書き込みを終えたあと、待っていた作業者は最初に読んだ版を再確認する。要求、昇格の試行、確定を別々の操作として記述する。既存の `deadlock --ignore-stutter` で待機だけが可能な経路を取り、二つの Node.js ワーカーで待機と古い版の扱いを確かめる。

読み取りを保持する対照では4手の停止経路を取得し、両者が昇格を再試行しても状態が変わらないことを二つのワーカーで再現した。読み取りを手放す正常版は、明示検査と TLC でワーカーごとの弱公平性のもと両者が結果を得る。版を照合しない対照では8手で先行する書き込みを上書きした。参照・明示・SAT・TLC が違反を検出し、rprob は8手の操作列を返した。SAT の `steps` は初期状態を含むので、8操作の違反を含む範囲を9にした。[モデル](../../examples/model-patterns/worker-locks/upgrade.ideal) · [接続試験](../../tests/model-patterns/worker-upgrade.test.ts)

## 複数行を読んだ退勤判断と書き込みの有効性を分ける

二人が「相手も当直している」と読んだあと、それぞれが別の行を外すと当直が空になる。最初に読んだ名簿は接続ごとに保持する。書き込み時の読み取り競合と、再試行で相手がいないために退勤を拒否する判断を分ける。WAL の SQLite では同じ読み取りトランザクション内の書き込みを使い、読み取りを先に閉じる対照と比べる。モデルの有限範囲では当直を追加する操作がなく、名簿が元に戻る経路がないため、名簿の一致で読み取りの鮮度を判断できる。[SQLite の分離](https://sqlite.org/isolation.html)

再試行で名簿を読み直している間は前回の確定結果を保持し、次の確定時に関係の行を `++` で置き換える。結果が競合から拒否に変わる `submit` を前後条件で指定すると、二人が読む、片方が確定する、もう片方が競合する、読み直して拒否される、という6手が得られた。最終状態の到達条件だけでも拒否を探せるが、最初から一人だけの名簿を読んで拒否される4手も該当する。ソースと IR で6手の経路は一致した。[モデル](../../examples/model-patterns/sqlite-transactions/on-call.ideal)

rprob が返した4手の違反経路を二つの SQLite 接続で再生した。読み取りを保持した版は後着の更新で `SQLITE_BUSY_SNAPSHOT` を返し、再試行した版では最後の一人が残った。読み取りを先に閉じる対照は両方の更新を確定させ、4手目で空の名簿になった。正常版と故障版の不変条件と遷移性質は、参照・明示・SAT・TLC の判定が揃った。[接続試験](../../tests/model-patterns/sqlite-write-skew.test.ts)

## 復元された名簿と読んだ版を区別する

当直の一人を外して戻す操作を加えると、名簿の一致では読み取りの鮮度を判断できない。読み取った集合と版を別々に持ち、版を見ず値だけを照合する対照と比べる。SQLite WAL の読み取りを開いたまま書き込む方式と、読み取りを終了してから書き込みのトランザクションで版を比較する方式を、同じ Idealis の遷移に照合する。

二つの接続で再生すると、先に読んだ名簿は `V0`、同じ内容に戻った現在の名簿は `V2` だった。読み取りを開いたままの方式は `SQLITE_BUSY_SNAPSHOT` となり、新しいトランザクションで版を照合する方式も競合を返した。版を照合する方式は、間に書き込みがない場合には確定した。名簿だけを照合する人工故障では4手目に退勤を書き込み、版が `V3` に進んだ。参照・明示・SAT・TLC が同じ遷移性質の違反を検出し、rprob はソースと IR の両方で同じ4手を返した。モデルの版は、当直表の更新を別の版として表せるよう、4種類の列挙で有限化した。[モデル](../../examples/model-patterns/sqlite-transactions/snapshot-aba.ideal) · [接続試験](../../tests/model-patterns/sqlite-write-skew.test.ts) · [SQLite の分離](https://sqlite.org/isolation.html)

## 操作なしで初期表示を照合する

ログイン前に直接開いた保護画面では、最初の描画だけで実装がモデルとずれる場合がある。到達証拠は0手で成立するので、初期状態だけを検証し、記録と再生ができるようにする。モデル側では指定した設定と初期状態に型、事実、初期条件、不変条件を適用する。照合では初期の実測を一件要求し、実装側の操作は呼び出さない。

`validate` で `command` を省いた場合は、初期状態と既に受理した操作列から現在の状態を返す。導出値はその一時点のものを返す。未認証の保護 URL の正常版は Chromium で SignIn を表示し、起動時に Account を表示する人工故障はステップ0で差分が出た。1フレームの ITF から同じ結果を再現し、初期条件と合わない入力と観測の欠落をエラーにした。[モデル](../../examples/model-patterns/browser/bootstrap.ideal) · [接続試験](../../tests/model-patterns/bootstrap.test.ts) · [CLI の回帰試験](../idealis-check/tests/itf_replay.rs)

## 到達性を操作の引数ごとに集計する

旧デコーダーのモデルでは `sendLegacy` は到達可能でも、新しい登録に旧形式を送る引数は到達不能になる。操作単位だけ読むとこの区別が見えない。既存の単操作の引数一覧と同じ基準で、`coverage --instances` にモデル全体の一覧を加える。操作、引数、更新の分岐は同じ探索で調べる。引数一覧に予算上の上限を置き、列挙対象外の操作や探索が終わっていない引数を到達不能と混同しない。

パターン集の独立モデル123件とプロジェクト9件を状態上限2万で集計した。510操作はすべて到達可能。引数は869組が到達可能、37組が到達不能で、一覧を得た509操作は `dead-code --instances ACTION` と同じ判定を返した。補充操作は一覧の上限4,096組を超えるので `instanceCoverage: partial` となった。デコーダーのモデルではソースと IR・分岐マップの結果が一致し、IR 単体でも同じ引数一覧を得た。[CLI の回帰試験](../idealis-check/tests/coverage.rs)

## 旧形式を送受信する登録を型で指定する

登録の入れ替えモデルでは新旧の登録をどちらも停止し、制御メッセージを受け取れる。旧形式の送受信だけは旧登録に限られる。固定された分類を列挙型にし、共有する操作では両方を和の型で受け取る。停止済み・送信済みのように時点によって変わる条件はガードに残す。生成スキーマと実行時の事前検証で、型に合わない引数が実装に届かないことを確かめる。

旧形式の受領記録も旧登録だけに絞ったところ、`registration & sent` は旧登録の要素しか含まないのに全登録の集合として型検査されていた。`&` は、片方の sort がもう片方に含まれる場合に狭い sort を採る。二項関係では左右の列を別々に判定する。二項関係の対照は参照・明示・SAT と IR の往復で照合した。[型検査と IR の回帰試験](../idealis-check/tests/ir.rs)

変更前後で到達可能な676状態は全件一致し、TLC の `SafeRetirement` も成立した。新しい登録を `sendLegacy` や `takeLegacy` に渡すとスキーマ検査で拒否される。停止は入れ替え前ならガードで拒否され、入れ替え後には受理される。132入力で引数を再集計し、到達可能869組のまま、到達不能が37組から35組になった。[モデル](../../examples/model-patterns/crash-recovery/decoder-membership.ideal) · [実行前検証の回帰試験](../idealis-check/tests/coverage.rs)

## カーソルの原点と読み取れるレコード位置を区別する

購読モデルの `Zero` は読み取り位置として使えない。原点とレコード位置を別の列挙型にし、カーソルには両方の和の型を使う。次の位置へ進む関係は、原点かレコード位置から次のレコード位置へ写す。有向グラフの両端の sort に包含関係がある場合、正の長さの閉包はその始点と終点の型を保つ。根を含む到達集合は根と終点を両方含める型にする。購読先ごとの上限は動的なガードで表す。

変更前後の到達可能な8,990状態は一致した。`read` は到達可能な6組を保ち、到達不能は6組から3組に減った。初期状態での `Orders/Two` はスキーマを通ってガードで拒否され、`Orders/Zero` は入力型で拒否された。閉包と到達集合の型の違いは小モデルで参照・明示・SAT・rprob と IR の往復を照合した。[購読モデル](../../examples/model-patterns/subscriptions/partition-snapshot.ideal) · [型と IR の回帰試験](../idealis-check/tests/ir.rs)

購読モデルの `PublishKeepsBufferedSuffix` は TLC でも成立した。

## 別経路の終端通知を適用済みの位置まで待つ

制御の終端通知と二つのデータを別の経路で送る。終端通知には送信分の末尾を含めるが、到着済みの最大位置は適用済みの連続した範囲と区別する。到着、適用の試行、終端の確定を独立した操作にして、後のデータと終端通知が先に届く経路を探す。終端の前に全送信分を適用することと、順序を飛ばさないことを別の性質として検査する。

三つの MessageChannel に送信し、終端通知と2件目を1件目より先に受け取る5手の経路を再生した。正常版は6手目の適用と7手目の終了を保留し、1件目の受信後に順に適用して終了した。空のストリームはデータなしで終了した。同じ経路を使うと、順序を飛ばす故障は6手目、末尾を受けただけで終了する故障は7手目で実装の差分になった。rprob の全探索では各故障の最短反例は4手と5手だった。[モデル](../../examples/model-patterns/stream-terminal/split-terminal.ideal) · [接続試験](../../tests/model-patterns/split-terminal.test.ts)

二つの安全性について参照・明示・SAT・TLC の判定が揃った。送信を閉じたあと、受信・適用・終了に弱公平性があれば終了に至ることを明示検査と TLC で確認した。公平性を削った対照は進行性に違反した。[進行性の宣言](../../examples/model-patterns/stream-terminal/split-terminal.ideal)

## 代入値を選ぶ条件にも到達経路を付ける

別経路で届く終端モデルの `close` では、データが0件・1件・2件のどの境界を選んだかを知りたい。代入の右辺が `if` のとき、直接つながる then・else の条件を既存の分岐探索に渡す。更新グループに入った後の代入も、実行される経路だけを数える。条件を別の演算の内側で評価する場合や、導出式を展開した箇所を扱うには式の評価位置が要るため、今回は一覧の対象外と明示する。分岐マップでソース位置を保存し、既存のマップも読めるようにする。

`close` では、データ0件・1件・2件にそれぞれ1手・2手・3手で到達した。ソースと IR＋分岐マップ v2 の結果は一致した。旧バイナリが生成した v1 のマップから更新グループも再生できた。パターン集の133入力を状態上限2万で検査し、新しく列挙した112腕は111腕が到達可能、1腕が到達不能だった。到達不能だった受領記録の復旧モデルでは、`install` が受け入れる必須版を `AfterClose` に固定しているため、復旧後に受付境界を開く腕は使われない。[終端モデル](../../examples/model-patterns/stream-terminal/split-terminal.ideal) · [復旧モデル](../../examples/model-patterns/crash-recovery/receipt-checkpoint.ideal) · [回帰試験](../idealis-check/tests/branches.rs)

## 代入値の到達不能にも理由を付ける

受領記録の復旧では必須版が閉鎖後に固定され、`install` が受付境界を開く値を選ぶことはない。値を選ぶ `if` にも `then expect unreachable "理由"` または `else expect unreachable "理由"` を置き、条件に到達したら経路とともに不一致を返す。更新グループと同じ注記として扱い、評価する IR に記録しない。診断で追える代入直下とその then・else の連鎖で使えるようにする。

通常版の期待は `matched`、予算内に探索が終わらないときは `unknown` だった。必須版を `BeforeClose` に変えると、閉鎖前の境界と台帳を受信してから `install` する3手で期待違反になった。同じ経路を `validate` で再生すると、最後の操作が `ServingKeepsFence` に違反した。注記を外した版と生成 IR が一致し、IR と分岐マップから注記付きの判定も復元できた。[復旧モデル](../../examples/model-patterns/crash-recovery/receipt-checkpoint.ideal) · [回帰試験](../idealis-check/tests/coverage.rs)

## 自動保存で応答の到着と反映を分ける

自動保存の要求はタブごとに送信時の版を持つ。古い応答も受け取り、未完了の要求から取り除く。保存済みの版を更新するのは、応答の版と編集中の版が等しい場合に限る。ガードは応答を受け取れる条件に使い、保存済みの版の更新だけを条件付きにする。性質は応答処理の前後を比べる `transition … on finish` で書く。

対照では古い応答でも保存済みの版を更新する。規則 ID から違反経路を得ること、さらに新しい応答のあとに古い応答が届く経路をモデルから取得できることを確認する。正常版と故障版の Node.js で応答を非同期に届け、採取した観測の ITF から同じ判定を再現する。

最初の実行では、Pkl のスキーマで省略すると空になる `aliases` が、手書きの仕様 JSON では必須になっていた。小さな仕様を直接書けるよう、スキーマに空の既定値がある一覧は JSON でも省略できるようにする。用語や規則の必須フィールドは既存のまま扱う。

正常モデルの規則は成立し、版比較を外すと最短3手で違反した。新しい版を保存してから古い応答を受け取る5手の経路も取得した。実装の Map では未送信の行を持たないが、二項関係の観測 JSON では各タブのキーを含めて未送信を `null` で埋める必要があった。観測の形を揃えると正常版は両経路で一致し、故障版の差分は同じ位置と値で ITF から再現した。[実行手順](../../examples/model-patterns/autosave/README.md) · [接続試験](../../tests/model-patterns/autosave.test.ts)

## 探索前に検査器の対応範囲を確認する

注文の時相性やログ再開の有限整数では、モデルが型検査を通っても検査器ごとの対応が異なる。問いごとに登録済みの検査器を並べ、実行できる範囲または対象外の理由を返す。判定には通常検査と同じ `supports` を使う。rprob の経路探索は通常検査の選択肢と別に表示し、実際の経路探索で使う変換を一度だけ試す。適用範囲を示すだけなので、探索の判定や予算内に終わるかどうかは出力しない。

`idealis-check capabilities` で自動保存の有限整数を調べると、通常検査で SAT が返す非対応理由と、rprob の経路探索が返す非対応理由がそれぞれ一致した。終端通知の進行性には明示検査器を表示し、同じモデルの到達性は rprob でも検査できた。rprob の実行で5手の経路を得た。JSON IR に欠落の印があれば、通常検査と同様に一覧を返さず拒否する。[検査器の選び方](../idealis-check/README.md#see-available-checkers-before-searching) · [CLI の回帰試験](../idealis-check/tests/capabilities.rs)

## 条件をそのまま Bool 値として使う

受領記録の復旧モデルは、現在の版と台帳の条件を満たすかどうかを導出値として読み取る。`bool { 条件 }` で条件ブロックを一つの Bool 値にする。`if { 条件 } then true else false` と同じ式へ展開して、型・多重度とバックエンドの意味を揃える。裸の `bool` は識別子として使え、同名のレコードを宣言した場合はレコードリテラルを優先する。明示的な then・else の分岐を点検したい箇所では既存の条件式を使う。

復旧モデルの変更前後で生成 JSON IR がバイト単位で一致した。復旧中止で `ready` が真になる経路は5手、偽のままの経路は1手で到達した。`AbortUsesVerifiedLocalState` は参照・明示検査の両方で成立し、`install` の既存の到達不能注記も一致した。[復旧モデル](../../examples/model-patterns/crash-recovery/receipt-checkpoint.ideal) · [IR の回帰試験](../idealis-check/tests/ir.rs)

## セマフォの予約と取得通知の間でキャンセルする

待機列の先頭に許可を予約してから、取得の Promise を解決するまでにキャンセルが届く。予約、利用中の許可、既に予定された通知を別々に持つ。キャンセルは予約を返し、配送済みの通知だけが現在の予約を利用中へ移す。古い通知が残っていても、次の予約を取り消したり上書きしたりしてはならない。

次の人へ予約したあと、古い取得通知を配信する経路を `witness-step` で探す。正常版と、古い通知で現在の許可を書き換える故障版を、同じ経路で照合する。予約を返さない故障も、キャンセル直後に検出できるか確かめる。二つの待機者と一つの許可までを扱い、通知の順序はテスト用の配送境界で制御する。

待機中か予約済みの要求は、許可の返却・次の予約・通知が継続して可能なら、いずれ取得かキャンセルへ進むという条件も検査する。返却と通知には引数ごとの弱公平性を課し、公平性を外した対照では待機が終わらない経路が出るか確かめる。

参照・明示検査は安全性の判定が一致し、変更したモデルでは予約を返さない違反が最短4手、古い通知が状態を変える違反が最短5手だった。次の待機者に再予約済みの条件を指定すると7手の経路が得られた。同じ経路を Node.js に渡すと予約の漏れはキャンセル直後の5手目、古い通知の上書きは7手目で差分になった。正常版は配送をもう一手進めると、次の待機者に許可を渡した。明示検査と TLC は `WaiterSettles` の判定が一致し、弱公平性を置けば成立し、外せば違反した。TLC は両方で43状態を調べた。[モデルと再生手順](../../examples/model-patterns/semaphore/README.md)

## 重み付きセマフォで先頭の要求が待ち続ける経路を再生する

許可二つをそれぞれ個体として持ち、各要求が保持する許可を二項関係で表す。空きの個数と要求の重みを比較し、同じ許可を二人に渡さないことと、取得した許可の個数が要求に一致することを別々に検査する。取得できる軽い要求を優先する対照は、FIFO 版の取得ガードだけを変更する。

重い要求が先頭に来た後に取得へ進む性質を、取得・返却に弱公平性を置いて調べる。軽い要求の追い越しを許した対照では、空きが二つになるたびに軽い要求が一つを確保し、重い要求の取得は断続的にしか有効にならない経路を探す。引数ごとの強公平性を置いた判定とも比べる。循環反例の前置きと閉路を取り出し、実装では閉路を有限回繰り返して観測する。

既存の循環反例の再生関数はリポジトリ内の例から使える。配布パッケージでも同じ関数を使えるようにし、閉路を展開した操作列で実装との照合まで通す。

FIFO 版では弱公平性で進行性が成立し、追い越し版では破れた。追い越し版でも取得に引数ごとの強公平性を置くと成立した。明示検査器と TLC は3条件すべてで同じ判定だった。参照・明示検査で、許可の所有と要求した数の不変条件は両版で成立した。したがって個数の検査と進行性は別の故障を捉える。

循環反例は前置き2操作の後に軽い要求の登録・取得・返却を含む。Node.js の照合では検査器が返した閉路を二周し、各周の最後が入口の状態に戻り、重い要求が先頭のままであることを確認した。配布パッケージの入口に `repeatedTemporalScenario` を追加した。[モデルと再生手順](../../examples/model-patterns/semaphore/README.md#重み付きの要求を追い越すとどうなるか)

## 最初に収まる要求を選んでも空きがそろわない

許可二つを、初期状態では二人の軽い要求が一つずつ保持する。待機列から今の空きに収まる最初の要求だけが取得できるようにする。空きに収まる要求の集合を作り、列の数値添字で、それより前に収まる要求がないことを記述する。前の例で使った任意の待機者の取得を許す対照とは、取得ガードが異なる。

重い要求に引数ごとの強公平性を課しても、空きが常に一つ以下なら取得が有効にならない。取得と返却を含む循環反例を取り出し、閉路のすべての状態で空きが二つそろわないことを確認する。待機列の先頭だけが取得できる版も同じ条件で検査する。

数値添字の量化は、試作時点では型検査に拒否された。`all i: Nat | …` と `some i: Int | …` を既存の `scope Int` の範囲に限って使えるようにする。Nat はその非負部分を使う。参照評価器、TLA+、JSON IR が既に持つ有限領域と量化の形式を再利用する。レコードなどの値型と `select` 自体の束縛領域は従来の範囲に置く。

参照・明示検査は許可の所有と重みの不変条件で一致した。明示検査器と TLC では、取得に強公平性を置いても最初に収まる要求を選ぶ版が違反し、先頭に限る版は成立した。TLC はいずれも45状態を調べた。Node.js は二人が取得と返却を行う閉路を二周再生し、各周で同じ状態に戻り、閉路内では一度も許可が二つそろわなかった。

`scope Int = -2..2` では、Int の負値と Nat の非負部分について参照・明示検査と生成 IR を照合した。選択式を別の選択式で参照するとき、展開後に束縛名が重なると型検査に拒否されたため、この例では `candidate` と `queued` を使い分けた。[モデル](../../examples/model-patterns/semaphore/weighted-first-fit.ideal) · [IR の回帰試験](../idealis-check/tests/ir.rs)

## 導出式の束縛を展開先から独立させる

重み付きセマフォで、候補集合と先頭候補をそれぞれ `select(candidate: …)` と書くと、内側の `derive` を展開したあとに束縛名が重複した。元の式ごとに解決した束縛を保ち、展開で使用側と重なった名前だけを変更する。元から同じ式に書いた名前の隠蔽は従来どおり拒否する。展開済みの式は既存の IR に載せ、同名版と手で変数を分けた版の判定と、IR の往復を比べる。

展開時に、参照先の束縛または導出名と重なる選択式・量化式の変数を付け替える。後から宣言された導出名と衝突する対照も加えた。型検査の途中で使う記号は既存の識別子形式に収めるため、JSON IR を読み戻すときも同じ束縛を復元できる。更新内の `let` では、選択式の変数を付け替えても、外側の操作引数への参照は残る。

回帰試験の最初の実行では、`Bool` や `true` の明示がない `bool { … }` で、Bool 型が補われないことも分かった。短い表記を実際に構文として読んだ箇所で Bool の使用を記録する。

重み付きセマフォでは内外の選択式をともに `candidate` とした。名前を分けた版と、生成 IR を読み込んだ版で検査レポートが一致した。[モデル](../../examples/model-patterns/semaphore/weighted-first-fit.ideal) · [IR の回帰試験](../idealis-check/tests/ir.rs)

## サーキットブレーカーが試験要求を一つだけ通す

通常時に出した要求が残ったまま、失敗を受けて遮断し、待機時間が過ぎて試験を開始する。要求には受理した世代を記録する。試験中に許可できる要求は一つで、古い世代の応答は処理済みにしてもブレーカーの状態を変えない。受付拒否も観測できる結果として扱う。冷却時間は経過の通知に抽象化する。

同じ試験中に別の受付を試みる経路と、現行の試験要求が保留中に古い成功が届く経路を別々に探す。Node.js では下流 Promise の完了順を操作列で指定し、通常版の観測と、試験を二つ通す故障・古い成功で閉じる故障の差を比べる。世代は三つとし、次がない世代での再遮断は探索の範囲から外す。

試験の完了については、下流からの完了通知が継続して可能なら届く、という弱公平性を置く。受付を拒否した競合と、下流が応答しない停滞を別の性質で確かめる。

通常版は試験の一意性と古い応答に対する前後条件を満たした。対照モデルでは参照評価器と rprob が、二件目の受付と古い応答の違反をいずれも最短5手と判定した。古い成功の前に現行の試験が保留中という条件を加えると6手になった。Node.js では試験の重複受付を5手目、古い成功による閉鎖を6手目で検出した。現行の試験の成功と失敗は同じ前置きから両方再生できた。

明示検査器と TLC は、完了通知に弱公平性を置く場合は進行性が成立し、外した場合は違反すると判定した。TLC は両方で708状態を調べた。SAT はこのモデルのシグネチャ数が上限を超えるため、対応一覧では対象外と出た。[モデルと再生手順](../../examples/model-patterns/circuit-breaker/README.md)

## 有限整数のログ再開を rprob でも照合する

圧縮後のログ再開は、連番と集計値を一値の Nat として保持する。rprob で有限の Int と Nat を既存の一要素ビット表現に載せ、演算や比較の途中は符号付き整数で評価する。演算途中の値がスコープ外でも比較でき、状態へ保存するときだけ保存先の値域を検査する。値域を出た経路と多重度の違反は参照評価器と同じ判定にする。最初は単項の一値整数を対象にして、ログ再開の判定・最短経路と、負数・境界逸脱の対照を調べる。

ログ再開の通常版は rprob と参照評価器で一致し、スナップショットが必要になる最短経路は3手だった。復旧時の合計値を一つ減らした対照では、両方が同じ最短5手の違反と終状態を返した。ライブ側の合計を使う別の対照では、6手の違反を返す一方、後続の探索が整数スコープを外れるため探索は未完了だった。符号付きの対照では、負数から Nat への保存と、Int の範囲を超える保存のどちらも宣言違反と区別した。[差分テスト](../rprob/tests/reference.rs) · [rprob の対応範囲](../rprob/SUPPORT.md)

## 購読先ごとの整数カーソルを rprob で検査する

購読の保持境界では、購読先をキーにした `Client -> one Nat` に読み取り位置を持つ。既存の二項関係に有限整数の行を載せ、行から取り出した値を算術や比較に使う。計算した一値をキーの行に保存するときは、対応する組を作り、保存先の値域を検査する。空の任意行や複数行の投影を式で比較する場合は、整数の集合として判定する。

ログ保持の通常版と、最も進んだ購読先に合わせて先へ圧縮する故障を比較する。型検査後に値を計算して行を作る経路と、行を欠く宣言違反、値域を外れる保存を別々に照合する。

計算した直積を保存する場合は、値域を外れたことをビット値と別に返す。上書きの右辺や関係の和で新しい組が残る場合に使い、64ビットすべてを組に使えるようにした。比較では、スコープ外の一値、空の行、複数行の投影を分けて判定する。

保持境界モデルで参照評価器と rprob の検査結果が一致した。早く進んだ購読先だけを見て圧縮する故障の最短反例は両方とも2手で、整数引数と終状態が一致した。通常版の `Fast=2`、`Slow=0` に至る2手を rprob から得て、既存の HTTP・SQLite 試験の前置きに使った。値域と行の多重度は、固定行列と疎な関係で照合した。[保持境界のモデル](../../examples/model-patterns/stream-terminal/retention.ideal) · [差分テスト](../rprob/tests/reference.rs) · [実装照合](../../tests/model-patterns/stream-retention.test.ts)

## 整数の集合と任意値を rprob で検査する

ブラウザが同じ画面に戻ると、古い要求と新しい要求の訪問番号を同時に保留できる。保留番号は `set Nat`、画面に反映した番号は `lone Nat` として持つ。整数集合も既存のビット集合に載せ、空・必須・一値の違いは多重度で検査する。式の途中で宣言範囲外の整数を含む集合は、その整数を評価中だけ保持する。差集合で取り除いたあとに保存できる場合と、値が残って保存先の範囲を外れる場合を区別する。

再訪と自動保存の判定を参照評価器と比較する。再訪の経路は rprob から取得し、古い応答を実ブラウザで再生する。

再訪の通常版と同じ URL だけを見て古い応答を受理する版、自動保存の通常版と古い版を反映する版で参照評価器と判定が一致した。故障時の最短反例はそれぞれ4手と3手で、idealis-check が返した経路と終状態も一致した。再訪の通常版の4手を rprob で得て、古い応答を届ける一手を加え、Chromium で正常版と故障版を照合した。

途中の整数集合から範囲外の4を取り除く対照は完了し、残す対照では第1手でスコープ逸脱を報告した。途中の集合の要素数と、範囲外の値が重なったときの積集合の多重度も照合した。空にできる任意値と、空にすると宣言に違反する `some Int` は別の判定になった。[差分テスト](../rprob/tests/reference.rs) · [Chromium の照合](../../tests/model-patterns/navigation-activation.test.ts)

再訪の経路はソースと生成 IR でも一致した。フィルター付きストリーム、EventSource、未確定位置から再開するモデルでも、それぞれ2手、4手、6手の到達経路と終状態が参照評価器と一致した。

## rprob のスコープ逸脱を操作列で返す

値域を外れた状態はビット表現に収まらない。rprob の探索では逸脱を検出した最後の操作と、その直前までの親経路を保存する。`witness … Scope --checker rprob` で選んだ経路だけを参照ランタイムで実行し、最後が実際にスコープ逸脱になることを確認して範囲外の整数を出力する。参照探索は行わない。通常の探索では範囲外の状態を引き続き探索の対象に含めない。

単項整数と購読先のような整数行を対照にして、範囲を外れた値、最後の操作の引数、同時に更新した別の値が参照評価器の経路と一致するか調べる。

単項の加算と、整数行・整数集合・Bool の同時更新で、参照探索の経路と終状態が一致した。予算1で逸脱に届かない対照は経路なしの未確定になった。範囲 `0..1` のカウンターでは、`validate` も二回目の加算を `Scope` の逸脱として拒否した。

ログ再開の故障版では、スナップショットの集計値にライブ側の値を混ぜると、8手目に `replicaTotal` が6の上限を超えて8になる経路を得た。参照探索と rprob の JSON が一致した。この経路を通常の `validate` に渡すと、より早い段階の `ReplicaValueMatchesPrefix` の違反が報告される。[ログ再開モデル](../../examples/model-patterns/lease/feed-compaction.ideal) · [CLI の回帰試験](../idealis-check/tests/witness.rs)

## レコードで保持した値と世代を rprob で検査する

CAS の値と世代は `Word { slot, tag }` にまとまっている。有限のフィールドの組を宣言順に並べ、レコード値に既存のビットを割り当てる。フィールドは値のビットから取り出し、二項関係を投影するときは元のキーを保つ。保存時にフィールドの値域を外れた場合は、そのレコードを状態に加えず、通常のスコープ逸脱として扱う。

値と世代を両方比較する版と値だけを見る故障版、入れ子の構築とフィールドの投影を参照評価器と照合する。生成した CAS の経路は既存の worker 試験でも使う。

故障版では `load`、`write(B)`、`write(A)`、`cas` の4手で `NoStaleSuccess` が破れた。参照評価器と rprob の JSON は一致し、終状態の `current` は `Word { slot: C, tag: 3 }`。正常版の到達経路を Node.js の Worker で再生し、世代が残る場合と周回する場合の差を確認した。入れ子のフィールドの投影と `Scope` の終状態は固定行列と疎な関係で参照評価器に一致した。構文と IR の変更は不要だった。[差分テスト](../rprob/tests/reference.rs) · [Worker の照合](../../tests/model-patterns/aba.test.ts)

## 再送の応答を計算してキーごとに保存する

オフライン編集では新しい版番号を含む応答を、現在の送信と永続化した受領記録の両方に保存する。モデルの `let savedReply = Reply { … }` と `receipts ++ request -> savedReply` を共有する。rprob の行更新は、整数またはレコード値を検査付きで評価し、既存の直積・上書きを使って行を組む。空のキー集合は空の関係を作る。保存されるフィールド値が値域を出れば `Scope` とする。

既存の再送モデルと保存済み応答を作り直す故障版を照合する。別の小モデルで二つの行を保持しながら一方を更新し、空キーの直積と範囲外の保存を固定行列と疎な表現で比べる。

`capabilities` はオフライン編集の7問すべてで rprob の経路探索を利用可能と報告した。正常モデルの3経路は2手、4手、4手で、ソースと生成 IR の JSON は一致した。これらを HTTP・SQLite の試験で再生した。保存済みの `Conflict` を `Saved` として作り直す故障は3手で検出され、参照評価器と rprob が同じ操作列と終状態を返した。小モデルでは空キーが両行を保持し、左の行を範囲外へ進めた2手の `Scope` 経路と終状態が参照評価器と一致した。[モデル](../../examples/model-patterns/offline-merge/retry.ideal) · [差分テスト](../rprob/tests/reference.rs) · [HTTP・SQLite の照合](../../tests/model-patterns/offline-retry.test.ts)

## 応答のタグとペイロードを有限探索に載せる

注文の未処理・確定・拒否は一つの `variant` で表す。タグによって必要な値が変わるため、レコードのフィールドに状態と任意値を別々に置く場合に比べ、例えば「未処理なのに領収書がある」状態を型で除外できる。rprob はタグ順に値を割り当て、引数なしのケースを一値、値付きのケースをペイロードの候補数だけ数える。値型の依存順は Idealis の順序を使う。 `is` はタグのマスク、`payload` は該当するタグの値からの射影で表す。入れ子にして保存する値が範囲を出る場合は `Scope` を返す。

注文の到達経路を HTTP で再生し、フェイルオーバー後の応答の再送は正常版と権限確認順を入れ替える故障版で比較する。時相の問いと列の扱いは独立に点検する。

注文の確定と拒否の経路を rprob で取得し、既存の HTTP 試験で再生した。フェイルオーバー後に旧所有者を先に拒むと、元の `Stored(Receipt)` を返すべき再送が4手で `Fenced` になった。参照評価器と rprob の終状態は一致した。入れ子の値だけが範囲を出る対照では、2手目の `Scope` と逸脱時の値が一致した。文法と型付き IR は共通のまま、Idealis の値型の依存順をアダプターから取得できるようにした。[注文](../../tests/model-patterns/checkout.test.ts) · [復旧の差分テスト](../rprob/tests/reference.rs)

## 受信順と送信終了を有限メールボックスで分ける

配送チケットは、キューが一時的に空でも、送信終了を表す `Seal` を受信するまで再利用できない。 `sequence Mailbox = Frame, max = 2` で順序と重複を保持し、`at`・`tail`・`append` で FIFO を書く。rprob では長さ順、同じ長さでは要素の宣言順に列を符号化する。途中で長くなる列は演算中に保持し、保存する時に最大長を確認する。

排出の正常版と送信時点で解放する故障版を参照評価器と照合し、MessageChannel で再生する。列の境界は空・重複・長さ超過・式の途中で長くなってから短くなる対照で確認する。

`SealQueuedWhileRetiring` は4手、`CancelledBeforeSend` は2手、`ReusedTicketDelivers` は7手で到達した。3経路の JSON はソースと生成 IR で一致し、既存の MessageChannel 試験は前の2経路を使った。送信で解放する故障版は3手で `PostingTheSealDoesNotReleaseTheTicket` を破り、先頭に `Seal` が残った終状態まで参照評価器と一致した。長さ超過を保存する対照は整数スコープなしでも `Scope` になり、`tail(append(queue, B))` では最大長の列を正しく一つずらせた。ストリームの `after(received) = append(before(received), chunk)` も参照評価器と照合した。

パターン集で `sequence` を宣言する15ファイルのうち、単独モデル14件を `idealis-check capabilities` で確認した。11件で有限経路を利用でき、残る3件は全値を共有する64 atomの上限を超えた。4種類のコールバックを長さ4まで並べる Node.js の題材では、列候補だけで341通りになる。配送の公平性付きの問いは引き続き別の検査器で扱う。[配送のモデル](../../examples/model-patterns/subscriptions/delivery-ticket-drain.ideal) · [差分テスト](../rprob/tests/reference.rs) · [MessageChannel の照合](../../tests/model-patterns/delivery-ticket-drain.test.ts)

## 配送とロックの公平な循環を有限グラフで調べる

公平性付き進行性では、到達した状態だけでは待ち続ける経路を判断できない。rprob の有限探索に状態遷移と具体的な操作引数を保持する経路を加える。 `eventually` は初期状態から、`leads_to` は要求が成立した状態から、応答を通らずに続く循環を探す。弱公平性はループ内で無効になる状態か、該当する非停止の遷移を必要とする。強公平性は、ループのどこかで有効なら該当する非停止の遷移を必要とする。公平性の照合には状態対を使い、同じ状態対を生む別の操作でも成立する。

配送では正常な受信と受信を待ち続ける対照を比べる。競合ロックでは操作全体と引数ごとの弱・強公平性を分け、rtlc の判定と参照評価器による反例の再生を照合する。

配送では受信できる正常版で成立した。送信者がいなくなったあと受信も禁止する対照では、`allocate(First) → cancel → seal` の後で状態が変わらないループに至った。rprob と rtlc がともに違反を返し、rprob の JSON を独立した `checker-verify` に渡して再生できた。競合ロックは操作全体の強公平性と引数ごとの弱公平性で違反、引数ごとの強公平性で成立した。

パターン集の単独モデルに宣言された32問を、各問2万状態、1回10秒の上限で比較した。成立28問、違反4問で一致した。時相探索では、初期条件が全変数を固定するときにその一候補を数える。これを適用する前は、回路遮断・ロック昇格・グラフ公開の3問が初期候補の状態予算で未確定だった。配送を状態上限1で実行した対照は引き続き未確定を返した。[配送](../../examples/model-patterns/subscriptions/delivery-ticket-drain.ideal) · [競合ロック](../../examples/model-patterns/worker-fairness/competitive.ideal) · [CLI の照合](../idealis-check/tests/capabilities.rs)

## rprob の判定を通常の検査コマンドで比較する

`idealis-check MODEL --question NAME --checker rprob` で有限の安全性・到達性・時相を検査できるようにする。 `capabilities` と `--checker all` には同じ対応判定を使い、自動選択では既存の完全検査器の優先順を保つ。有限の問いは状態グラフや反例を保存しない探索を使い、時相の違反は通常の判定と `witness` で同じ循環を再生する。予算切れ、空、範囲外、対応外を別々に扱う。

注文の確定、配送の進行性、競合ロックの違反を CLI とソース・IR で比べる。既存の検査器を含む回帰試験でも判定を照合する。

注文の確定は2手で到達し、配送の進行性は成立した。競合ロックの操作全体の強公平性では、通常の `answers[].lasso` と `witness` の循環が一致した。3問ともソースと生成 IR の出力が一致し、競合ロックでは `all` の rtlc と rprob も一致した。状態予算1の配送は `unknown` で CI の期待判定に通らず、反例の検証予算を使い切る対照も循環を返さない。

全検査器の照合では、整数を含まない出荷モデルでタグ付きの値を二項関係の行に保存すると rprob が異常終了した。整数・列に加えてレコードと variant があるときも保存時の検査を使い、同じ Pkl 由来の出荷モデルで回帰を確認した。[CLI の試験](../idealis-check/tests/capabilities.rs) · [出荷モデルの回帰試験](../idealis-check/tests/adapters.rs)

## タイマーの予約と開始済みコールバックを分ける

タイマーが発火する前の取り消しと、開始済みの非同期コールバックが結果を返す時点を別の操作にする。モデルは保留中の予約、開始済みの世代集合、公開を許す現行世代を持つ。期限経過は予約を開始済みに移し、取り消しは予約と公開権限を外す。コールバックが完了した時点で世代を照合する。実時間からの誤差や完了時刻に対する前提は置かない。

Node.js の MockTimers で期限だけを進め、開始済みのコールバックは独立した Promise で指定順に完了させる。予約の解除を省く故障と世代確認を省く故障を、それぞれの経路で検出する。

モデルの故障対照では、取り消し時に予約を残すと2手目、古い完了を無条件に公開すると4手目で違反した。参照評価器・rtlc・rprob の最短深さと、rprob のソース・生成 IR の判定が一致した。Node.js では三つの経路を正常版と故障版で再生した。取り消したコールバックが開始する差分、取り消し後の古い公開、新しい公開を古い結果で上書きする差分をそれぞれ検出した。操作前後の条件と世代集合で区別できたので、今回のモデルには時間型や新しい構文を導入しなかった。[モデル](../../examples/model-patterns/node-event-loop/cancel-timer.ideal) · [再生試験](../../tests/model-patterns/cancel-timer.test.ts) · [Node.js MockTimers](https://nodejs.org/api/test.html#class-mocktimers)

## 非同期競争の決着と資源の後始末を分ける

二つの接続試行を競争させる。最初の成功または失敗で呼び出し元への結果が決まる。もう一方は後から終了し、成功すれば別の資源を返しうる。結果は `Racing | Won(Candidate) | Rejected(Candidate)`、終了した試行と保持している資源は別の状態にする。勝った資源を解放した後も決着は保持する。

`Promise.race` を実際に使い、各試行が成功したときに作る MessageChannel の `close` イベントを観測する。勝者を保持したまま、先に失敗した場合、勝者を既に解放した場合の三経路で、遅く到着した資源を閉じる責任を検査する。[ECMAScript の Promise.race](https://tc39.es/ecma262/multipage/control-abstraction-objects.html#sec-promise.race) · [Node.js の MessagePort.close](https://nodejs.org/api/worker_threads.html#portclose)

正常モデルの7問は参照評価器・rtlc・rprob で一致し、ソースと生成 IR の出力も一致した。敗者の資源を保持する故障版は2手で `LateSuccessDisposesItsResource` を破った。Node.js の再生では、三経路それぞれで、返された結果を保ったまま敗者のポートが残る差分を検出し、保存した ITF から同じ差分を再現した。モデルでは両端の `close` イベントを観測した後を操作の境界とし、既存の variant と操作の前後条件で記述した。[モデル](../../examples/model-patterns/node-event-loop/race-resource.ideal) · [再生試験](../../tests/model-patterns/race-resource.test.ts)

## 一度だけ通知したパルスを世代で待つ

レベルが立ってから元に戻る間に、待機側がまだ登録していないと通知を受け取れない。パルスを観測して先へ進む契約では、レベルと発行世代を別の状態にする。待機前に読んだ世代を `lone Nat` で保持し、登録時に共有世代と比較する。通知済みの世代も記録し、同じ世代の再通知を公平性で仮定できないようにする。

メインスレッドで共有配列を更新し、Worker で `Atomics.waitAsync` の同期の不一致と非同期の待機を区別する。レベルだけを比較する故障が、レベルが戻って通知が済んだ経路で停止するかを確認する。[ECMAScript の Atomics.waitAsync](https://tc39.es/ecma262/multipage/structured-data.html#sec-atomics.waitasync)

正常モデルの安全性と進行性は対応する検査器で成立し、ソースと生成 IR の出力が一致した。レベルだけで待機する故障は4手で `ChangedEpochCannotBlockOnPark` を破った。rtlc と rprob は `PulseEventuallyObserved` の違反も返し、rprob の循環は `checker-verify` で再生できた。実行試験では未登録の通知が0件を起こした後も、世代が変わっていれば処理を完了した。登録済みの経路では通知が1件を起こした。世代の上限は2で、消費時点の世代でパルスがあったことを観測する。[モデル](../../examples/model-patterns/wait-notify/pulse-epoch.ideal) · [Worker の再生試験](../../tests/model-patterns/pulse-epoch.test.ts)

## SQLite の同名セーブポイントをトランザクションと分ける

外側の `BEGIN` と、同じ名前を使う二つまでのセーブポイントを区別する。保存時の値を有限列の末尾に積み、`ROLLBACK TO` は末尾の値を復元して目印を残す。 `RELEASE` は目印を一つ外す。書き手と別接続が読める確定値は外側の `COMMIT` で揃う。

実行試験は書き手の値とトランザクション状態、読み手の確定値を観測する。同名の内側を巻き戻してもう一度書き込み、二度目も同じ目印へ戻れるか確認する。さらに最後の名前付きセーブポイントを解放した後、外側の `ROLLBACK` で書き込みが消えるかを調べる。[SQLite Savepoints](https://www.sqlite.org/lang_savepoint.html)

正常モデル7問で参照評価器・rtlc・rprob の判定が一致した。巻き戻し後に目印を外す故障と、解放で外側まで確定する故障は、どちらも3手で検出した。WAL の二接続では、前者は二度目の巻き戻しで外側の値を読み、後者は外側の確定前に別接続へ新しい値を見せた。正常版では内側の目印を解放すると外側の同名の目印へ戻れた。列末尾の参照を `derive topMark` にまとめる前後で検査結果が一致し、`some topMark` が更新時の一値を保証することも確認した。[モデル](../../examples/model-patterns/sqlite-transactions/savepoint-shadow.ideal) · [再生試験](../../tests/model-patterns/savepoint-shadow.test.ts)

## セーブポイントの名前から最後の位置を引く

異なる名前も混ざる三段のセーブポイントでは、列の末尾より前にある最後の同名の目印を選ぶ。名前とスナップショットを同じ長さの有限列に置き、名前から位置への関係を `++` で古い順に上書きして得る。 `one label.latest` をガードに書き、その位置で巻き戻し・解放する。

`one` を満たした関係式は、その後に一値として使える必要がある。参照評価器と rtlc に加え、rprob でも導出した関係から整数位置を読めるかを確認する。SQLite WAL の二接続で同名の後続目印を選び、その上にある別名の目印が巻き戻しで消えることを確かめる。[SQLite Savepoints](https://www.sqlite.org/lang_savepoint.html)

型検査で `one` の成立を後続の式に伝え、rprob は導出した join から整数を読むようにした。正常モデルの5問は参照評価器・rtlc・rprob で一致し、`++` の順序を逆にして最古の一致を選ぶ故障は5手で検出した。SQLite WAL では、巻き戻した後に上にあった別名を指定するとエラーになり、解放した後は古い同名の目印に戻れた。古い目印を先に選ぶ故障対照では、新しいスナップショットの代わりに元の値が読めた。[モデル](../../examples/model-patterns/sqlite-transactions/savepoint-named.ideal) · [再生試験](../../tests/model-patterns/savepoint-shadow.test.ts)

名前と値を一つのレコードにした列も試した。深さ3では列だけで85候補になり、rprob の共通64値枠を超えた。rtlc はレコードを含む列リテラルで到達性を照会すると `Invalid safety call phase` を返し、同じ問いを列の長さと各要素のフィールド比較で書くと6手で到達した。採用した二列の各候補数は15で、長さの一致を不変条件にした。右優先の上書きで位置の選択を共有できるが、三つの位置は明示的に列挙している。

## 列リテラルを下げるときの内包式の束縛を分ける

レコードを含む列リテラルを TLA+ に変換すると、複数の範囲を持つ内包式の後ろの範囲に、さらに内包式が現れる。範囲で参照できる名前は外側の字句環境で決まる。内側の一時スロットは、その範囲を評価する時点で既に埋まっているスロットの後ろに割り当てる。v1 と v2 のコンパイラでこの二つを分けた。

レコード二つの列を一度書き込むモデルに縮め、参照評価器・rtlc・rprob・TLC で一手の到達を確認した。名前付きセーブポイントの三段のレコード列も、リテラル比較のまま rtlc と TLC で6手の到達を確認した。その経路に一手の巻き戻しを加えて SQLite WAL で再生すると、書き手は `Staged`、別接続は `Original` を読み、観測はモデルに一致した。rprob の64値枠は引き続き二列を選ぶ理由になる。[束縛の回帰試験](../rtla-compiler/tests/binding_domains.rs) · [到達性の回帰試験](../idealis-check/tests/structured_temporal.rs)

## 304 のメタデータを該当するキャッシュ表現に反映する

一つの URL と一つの進行中の条件付き要求を扱う。保存した本文・強い ETag・鮮度設定をレコードにまとめ、送信時の ETag は独立に保持する。304 の ETag が現在の保存エントリーに一致する場合だけ鮮度設定を更新する。別の 200 が保存された場合やエントリーが削除された場合は、遅い 304 から本文や鮮度設定を公開しない。[RFC 9111 §4.3.4](https://www.rfc-editor.org/rfc/rfc9111.html#section-4.3.4)

Node.js の HTTP サーバーで要求を受けてから 304 の送信を保留し、別の 200 での置換とローカルの削除を差し込む。同じ表現の再検証を正常対照にして、別のエントリーへの鮮度設定の混入と、削除した本文の復活を分けて照合する。

正常モデル8問は参照評価器・rtlc・rprob で一致し、ソースと生成 IR の出力も一致した。タグが異なるエントリーへ 304 の鮮度設定を書く故障と、削除したエントリーを復活させる故障はどちらも3手で検出した。Node.js の HTTP では 304 の ETag と空の本文を読み、現在のエントリーが一致する経路だけ鮮度設定が変わることを確認した。本文・タグ・設定のレコードと操作の前後条件で記述し、試行の前提は選択された一つの表現と強い ETag に絞った。[モデル](../../examples/model-patterns/cache-refresh/conditional-304.ideal) · [HTTP の再生試験](../../tests/model-patterns/conditional-304.test.ts) · [RFC 9110 §15.4.5](https://www.rfc-editor.org/rfc/rfc9110.html#section-15.4.5)

## 固定の役割を型で分けるときに生成 API も比べる

ABA の `Slot = A | B | C` では `write` のガードが CAS 専用の C を常に拒む。比較用に `enum WriteSlot = A | B`、`enum CasSlot = C`、`type Slot = WriteSlot + CasSlot` とし、`write(destination: WriteSlot)` のガードから固定の拒否条件だけを除いた。モデルの15到達状態と rprob の3手の経路は同じだった。Go の `Write` の引数型が変わり、`Slot` も文字列型から interface になった。固定の制約を表す手段として既存の和型を使える。採用は生成先のコントラクトも含めて判断する。[比較結果](review.md#144入力での評価)

## スコープ逸脱の再現方法を検査器の一覧から引く

有限スコープを出る更新を調べるときは `witness MODEL Scope` を使う。モデルに宣言した問いとは別に、`capabilities` の `scopeWitness` に組み込み診断名と参照・rprob の探索可否を載せる。通常の検査で使う問いの一覧と、再現専用の診断を区別できる。

変更配信を縮めた対照では、1回の `append` で位置を1、合計値を2増やす。範囲を0から4に絞ると、参照評価器と rprob がともに3手目の位置3・合計値6を報告した。Node.js の入れ子 I/O では rprob の非対応理由が一覧と実行時で一致した。[有限範囲の対照](../../fixtures/rcheck/feed-scope.model) · [CLI の回帰試験](../idealis-check/tests/capabilities.rs)

## 範囲ごとに保存した本文の由来を持つ

固定長の本文を先頭と末尾の二つの範囲に分ける。要求を処理した時点の応答種別と ETag を `Reply` に束ね、受理の前に本文が差し替わる場合も探索する。保存先は `Part -> lone Tag` で、範囲ごとに本文の由来を記録する。一つの共通タグだけを状態に持つと、異なる本文の断片を誤って結合したことを状態から識別できない。

同じ強い ETag の 206 は結合できる。保存中のタグと異なる 206 はこの試作では破棄する。保存中のタグを `If-Range` に指定して不一致なら、200 の本文で両範囲を同時に置き換える。置き換え後に古い 206 が届く順序も扱う。前提は強い ETag 二つと互いに重ならない固定範囲二つ。[RFC 9111 §3.4](https://www.rfc-editor.org/rfc/rfc9111.html#section-3.4) · [RFC 9110 §13.1.5](https://www.rfc-editor.org/rfc/rfc9110.html#section-13.1.5)

参照評価器・明示探索・rprob で7問の判定が一致し、ソースと生成 IR からの結果も一致した。異なる 206 を保存する故障の最短経路は5手。Node.js の HTTP では同一タグの結合、別タグの破棄、200 の後に届く旧206の破棄を再生した。別タグの 206 を許す対照では、実際に保存した先頭と末尾から異なる由来を検出した。観測を ITF に保存すると、HTTP を再実行せずに同じ差分を照合できた。[モデル](../../examples/model-patterns/cache-refresh/range-assembly.ideal) · [HTTP の再生試験](../../tests/model-patterns/range-assembly.test.ts)

`accept` の分岐は全4腕に到達した。応答種別を選ぶ `let status = if …` は式内の条件として分岐の集計から外れる。二つの応答は今回の HTTP 再生で個別に確認した。[診断の課題](backlog.md#144入力の評価から進めること)

## 局所束縛の分岐を利用した代入から判定する

分割ダウンロードの `let status` は応答レコードの中で使うため、代入の先頭だけを見る診断では応答種別の選択を集計できなかった。代入から展開済みの値にたどるパスを元の `if` に対応づけ、利用箇所が複数あっても一行にまとめる。外側の更新の条件で選ばれた利用だけを数える。分岐マップ v3 にパスを保持し、条件の評価には実行用の IR を使う。通常の IR と v1・v2 の読み込みは従来の形式を使う。

`request` の両腕へ到達し、ソースと分岐マップ付き IR の診断は一致した。別名を経由する利用、両方の代入に現れる束縛、条件で片側だけ選ぶ束縛、未使用の束縛を対照で区別した。述語内の利用と、束縛の式の奥に書いた条件そのものは対象外。[CLI の回帰試験](../idealis-check/tests/branches.rs)

パターン集の独立モデル136件とプロジェクト9件で、各2万状態・壁時計2秒の `coverage` を実行した。全145入力で探索が完了し、新たに集計した7個の束縛条件の14腕すべてに到達した。全体では454腕に到達し、到達不能の10腕はすべて既存の期待と一致した。

## レコードの中に書いた条件を追う

HTTP 304 の保存エントリーで `policy` の選択をレコードのフィールドに直接書いた対照では、外側の更新が選ばれたときだけ内側の条件を評価する。フィールドの記述順が宣言順と異なる場合も、型付き IR の宣言順に沿ったパスを使う。対照では外側の両腕へ到達し、内側の不一致側だけが到達不能と判定された。分岐マップ v4 で、ソースを外した後も同じ診断を再現できた。

分割ダウンロードでは、応答種別を別の `let` に置く版、上書き式のレコードに直接書く版、レコード全体を `let` に束縛する版で、生成 IR と両腕の経路が一致した。述語の中は値の選択に加え、論理式の短絡や束縛変数を追う必要があるため別の診断課題とする。[回帰試験](../idealis-check/tests/branches.rs)

同じ145入力を再集計し、到達した腕は454から480へ増えた。新たに記録した26腕はすべて到達し、既存の到達不能10腕は期待と一致した。

## 合成した中断の理由とイベント通知を分ける

二つの入力と一つの合成シグナルを扱う。中断理由は入力を表す `Source`、コールバックごとに読めた理由は `Source -> lone Source`、通知順は最大3件の `Events` で表す。合成してから入力を中断すると、入力のイベントを通知する前に合成シグナルの理由が確定する。入力のコールバックがもう一方を同期的に中断しても、その理由は変わらず、合成側のイベントは両方の入力コールバックの後に届く。合成時点ですでに中断済みの入力が複数あれば、引数の順序で最初の理由を採る。[DOM の中断処理](https://dom.spec.whatwg.org/#abortsignal) · [Node.js の AbortSignal.any](https://nodejs.org/docs/latest-v24.x/api/globals.html#static-method-abortsignalanysignals)

今回の外部操作は、二つの入力のうち一方を最大一度だけ再入で中断する。コールバック内部は操作として分割せず、そこで読んだ理由と通知順を記録する。Node.js v24.22.2 で理由を元の Error オブジェクトの同一性まで照合した。リスナーで中断イベントを転送する故障対照は、同じ順序でイベントが届いても二つ目の理由を選んだ。モデル側の対応する故障も、参照・明示・rprob が2手で検出した。正常モデルの9問は三者が一致し、生成 IR でも同じ結果だった。実装で観測した差分は ITF から再照合できた。[モデル](../../examples/model-patterns/cancellation/abort-composition.ideal) · [Node.js の再生試験](../../tests/model-patterns/abort-composition.test.ts)

## IndexedDB の要求成功とトランザクション確定を分ける

一つのストアの既存キーに対する `add` で `ConstraintError` を発生させる。先行する要求はすでに成功している。エラーイベントの既定動作に任せると成功済みの追加も巻き戻る。エラーイベント内で `preventDefault()` を呼ぶと、同じトランザクションに次の追加を要求できる。前者と後者を `Policy`、要求通知を順序付きの `Notices`、確定結果を `Result` で表す。[IndexedDB のトランザクションのライフサイクル](https://w3c.github.io/IndexedDB/#transaction-lifecycle)

新しい要求をコールバックの中で発行できるように、書き込み全体を一つの外部操作にした。個々の通知と重複エラー時点の公開状態は操作内の観測に残す。Chromium では `complete` または `abort` の後でストアを読み、接続を閉じて開き直した後にも同じ行を観測した。対象は一つの接続で実行する書き込みと、その後の読み取り。

`success` でアプリに行を公開する故障は、巻き戻しで行が消える場合と、最終的な行が正常版とそろう場合の両方で検出した。後者では重複エラー時点の観測で初めて差が出る。モデルの対照は参照・明示・rprob が1手で検出し、正常版の8問はソースと生成 IR で一致した。Chromium で取った故障の観測は ITF から再照合できた。[モデル](../../examples/model-patterns/browser/indexeddb-request-error.ideal) · [再生試験](../../tests/model-patterns/indexeddb-request-error.test.ts)

## 共有キューで登録元のコンテキストを保つ

一つの Node.js イベントループに二つのタスクを登録し、同じディスパッチャーから順番に実行する。登録時の値は `Request`、実行の観測値はディスパッチャーを含む和型 `Context` で表す。開始時、非同期の待機後、呼び出し元に制御が戻った時点の値を個別に記録する。キュー先頭を処理したことは `at(before(queue), 0).after(outcomes)` で検査し、更新前のタスク ID で更新後の結果を引く。[Node.js の AsyncLocalStorage.snapshot](https://nodejs.org/api/async_context.html#static-method-asynclocalstoragesnapshot)

Node.js v24.22.2 で、タスクごとに登録時の `snapshot()` を使うと、`setImmediate` の前後でコンテキストが保たれた。最初のタスクを例外で終了させてもディスパッチャーへ戻り、次のタスクは自分の値で実行できた。直接呼ぶ故障対照では、開始時と再開時の両方でディスパッチャーの値が見えた。参照・明示・rprob はモデル側の故障を最短2手で検出した。正常版の5問はソースと IR で判定が一致し、実装の差分は ITF でも再現できた。[モデル](../../examples/model-patterns/node-event-loop/async-context-queue.ideal) · [再生試験](../../tests/model-patterns/async-context-queue.test.ts)

## 即時の待機結果と登録後の期限切れを分ける

一つの共有位置を一回待つ。ゼロ期限でも値の比較が先で、不一致なら同期の `not-equal`、一致なら同期の `timed-out` になる。一致して正の期限を指定した待機は Promise を返し、期限に達すると `timed-out` で解決して通知の対象から外れる。`notify(0)` で起こす件数は0で、登録済みの待機は残る。モデルでは期限をゼロ・有限・無期限に丸め、有限の期限切れを操作として探索する。[ECMAScript の DoWait](https://tc39.es/ecma262/multipage/structured-data.html#sec-dowait) · [Atomics.waitAsync](https://tc39.es/ecma262/multipage/structured-data.html#sec-atomics.waitasync)

Node.js v24.22.2 では、有限の待機は Promise の解決を待ってから別スレッドで通知し、起床数0を確認した。無期限の待機には0件、次に1件を指定し、順に起床数0と1になった。実時間で通知と期限が接近する場合の順序は、この再生では固定していない。ゼロ期限の判定を先にする対照は3検査器で最短2手で破れ、実装の同じ差分も ITF で再照合できた。正常版の8問は参照・明示・rprob と、ソース・生成 IR で一致した。SAT は18シグネチャで上限16を超えた。[モデル](../../examples/model-patterns/wait-notify/wait-async-timeout.ideal) · [再生試験](../../tests/model-patterns/wait-async-timeout.test.ts)

## Web Locks の待機取り消しとコールバック開始後を分ける

単一の名前付き排他ロックを、保有者一つ、待ち行列、シグナルを中断した集合、要求が拒否された集合、コールバックを完了した集合で表す。待機中の中断は要求を列から除き、理由とともに拒否する。コールバック開始後は中断シグナルを観測しても、コールバック自体が終わるまでロックは残る。解放と次の待機者への引き渡しは一つの操作とし、ブラウザでは引き渡し先のコールバック開始まで待つ。対象は同一オリジンでコールバック開始の前後が明確な経路。[Web Locks の中断](https://w3c.github.io/web-locks/#abort-a-request) · [待ち行列の処理](https://w3c.github.io/web-locks/#process-the-lock-request-queue-for-a-given-resource-name)

Chromium の3ページで、`navigator.locks.query()` のクライアント ID と要求 Promise の結果を照合した。取り消しなしでは先頭が取得し、先頭を待機中に取り消すと次のページが取得した。取得後の中断で解放する故障と、待機中の中断を無視する故障は別の差分として観測し、ITF で再照合できた。モデルの対応する故障は参照・明示・rprob が最短3手、最短2手で検出し、正常版6問の結果はソースと生成 IR で一致した。[モデル](../../examples/model-patterns/browser/web-locks-cancellation.ideal) · [再生試験](../../tests/model-patterns/web-locks-cancellation.test.ts)

## 共有可能な状態と待ち行列の順番を分ける

一つの名前に対し、開始済みの共有ロック二つと、追加の排他・共有要求を一つずつ扱う。複数保有者は `set Client`、待機順は `Queue` に分ける。共有が許されるためには、排他ロックが保持されていないことに加え、先行する待機要求がないことが必要になる。`ifAvailable` はこの判定だけを観測する操作とし、取得できた場合はそのコールバックで直ちに解放する。[Web Locks の要求キュー](https://w3c.github.io/web-locks/#lock-requests) · [要求の処理](https://w3c.github.io/web-locks/#request-a-lock)

Chromium では排他要求がなければ複数の共有コールバックが動き、排他要求が待機中なら後続の共有要求は列に入った。先行リーダーの一人だけが解放した時点では列が動かず、最後の先行リーダーから排他、次に後続共有へと引き渡された。保持中のロックだけで `ifAvailable` を判断する対照は、実行では排他待ちを見落とし、モデルでは参照・明示・rprob が最短2手で検出した。正常版7問はソースと生成 IR で一致し、実装の差分は ITF から再照合できた。[モデル](../../examples/model-patterns/browser/web-locks-shared-fifo.ideal) · [再生試験](../../tests/model-patterns/web-locks-shared-fifo.test.ts)

## 終了時の非同期処理を終了コードと別に照合する

ほかにイベントループを維持する処理のない子プロセスで、最初の `beforeExit` または `exit` から一件だけフラッシュを予約する。通常の `setImmediate` は自然終了を延ばし、処理の後で `beforeExit` がもう一度発火する。`unref()` を付けたものや `exit` の中で登録したものは、この条件では実行されない。明示的な `process.exit(7)` は `beforeExit` を経由しない。[Node.js の終了イベント](https://nodejs.org/api/process.html#event-beforeexit) · [Immediate の unref](https://nodejs.org/api/timers.html#immediateunref)

起動から終了までを一つの外部操作にし、終了フックを列、非同期フラッシュを観測した位置を別の任意値で表す。Node.js の子プロセスから同期的に出力した各イベントと、親が受け取った終了コードを照合した。フラッシュを `exit` に移す故障では、終了コード0のままでフラッシュが失われた。参照・明示・rprob はモデルの故障を1手で検出し、正常版6問はソースと生成 IR で一致した。子プロセスで観測した差分は ITF から再照合できた。[モデル](../../examples/model-patterns/node-event-loop/process-exit-flush.ideal) · [再生試験](../../tests/model-patterns/process-exit-flush.test.ts)

## 非同期イテレーターの後片付けとエラーの優先順位を分ける

`for await...of` が一つの値を読んでから `break` する場合と、本体が例外を送出する場合を扱う。`return()` が始まっても、完了するまでは外部へ結果を返さない。正常な `break` では `return()` の拒否を伝え、オブジェクト以外を返す場合は TypeError になる。本体が例外を送出した場合は、後片付けを待った上で本体の例外を伝える。戻り値を持つ非同期 `return()` に対象を絞った。[ECMAScript の AsyncIteratorClose](https://tc39.es/ecma262/multipage/abstract-operations.html#sec-asynciteratorclose)

`leave` と `finishClose` を分け、終了理由と後片付けの結果を別の有限型で表した。Node.js では `return()` を保留したままイベントループを一度回し、外側が未確定のままであることを全6組で照合した。手書きの `finally` に置き換えると、本体のエラーの上書きと不正な戻り値の見逃しが起き、ITF で二つの差分を再現できた。モデル上の故障は参照・明示・rprob でいずれも2手、正常版7問の結果はソースと生成 IR で一致した。[モデル](../../examples/model-patterns/node-event-loop/async-iterator-close.ideal) · [再生試験](../../tests/model-patterns/async-iterator-close.test.ts)

## await using の解放を順に進め、先に起きた失敗を保持する

非同期に解放する二つの資源を扱う。内側の解放が失敗しても外側を解放し、外側が完了してから結果を公開する。新しいエラーを `error`、先にあったエラーまたは連鎖を `suppressed` として保持する。この試作で発生させる個々のエラーは単体の Error なので、連鎖を内側から外側への列で表せる。途中までの失敗と外部に返す失敗は別の状態に置く。[ECMAScript の DisposeResources](https://tc39.es/ecma262/multipage/abstract-operations.html#sec-disposeresources)

Node.js に直接 `await using` を実行させ、本体と二つの解放の成否8組を照合した。実際の `SuppressedError` の各枝から元の Error オブジェクトを同一性で確認した。手書きの `finally` の対照では本体と先に解放した側のエラーが失われ、差分は ITF から再照合できた。参照・明示・rprob は対応する故障を最短3手で検出し、正常版6問の結果はソースと生成 IR で一致した。[モデル](../../examples/model-patterns/node-event-loop/async-disposal-errors.ideal) · [再生試験](../../tests/model-patterns/async-disposal-errors.test.ts)

`record Layer { recent: Cause, earlier: ErrorChain }` と `variant ErrorChain = Ordinary(Cause) | WithSuppressed(Layer)` を組み合わせた対照は、型検査が再帰的な値型として拒否した。今回のように各ステップで一つの単体エラーを既存の連鎖に足す形なら、長さを制限した列で元の順序と同一性を照合できる。個々のエラーがさらに別の連鎖を持ち、分岐する場合は追加の表現が必要になる。

## エラーを ID と二種類の関係で表す

既存の `SuppressedError` を本体で投げ、解放側から同じものを再送出する場合と、同じメッセージと子を持つ別オブジェクトを送出する場合を比べた。オブジェクトの ID をエラーの値にし、`error` と `suppressed` を二つの関係に置く。根からの到達性と循環の有無は `reachableFrom` と `closure` で検査できる。二つの辺が同じノードに入る場合も、参照を共有したまま記述できる。[ECMAScript の DisposeResources](https://tc39.es/ecma262/multipage/abstract-operations.html#sec-disposeresources)

ラッパーだけを関係のキーと根に使う型にすると、初期候補の積は、全ノードが辺を持てる対照の `6^11` から `4 * 6^6` に減る。どちらも初期条件が選ぶ状態は一つ。rprob の既定予算では、全ノードを許す対照は `unknown`、ラッパーに絞ったモデルは7問に判定を返した。型を絞った後の結果は参照・明示・SAT と一致し、生成 IR からも再現できた。

Node.js では、実際の `SuppressedError` を参照同一性でラベル付けしながらたどった。共有すべきラッパーを複製する対照は参照・明示・rprob が最短1手で検出し、SAT も指定範囲で違反を返した。実行の観測で得た差分は ITF から再照合できた。[モデル](../../examples/model-patterns/node-event-loop/suppressed-error-graph.ideal) · [再生試験](../../tests/model-patterns/suppressed-error-graph.test.ts)

## rprob の予算に固定済みの初期候補を数える

エラーグラフの対照では、型から計算できる候補の積が大きく、rprob の通常検査が予算切れを返した。初期条件から既に固定できる各スロットの候補を先に絞る。値の集合が宣言に適合することと、候補全体が初期条件を満たすことは引き続き検査する。比較用の `Compiled::new` は、純粋な atom のモデルで従来の初期候補の予算計上を維持する。

関連する回帰試験では、全スロット固定、一部未固定、初期条件の矛盾を予算0・1・2・3・4・5・10で参照評価器と比較した。固定版は CLI で予算3で初期状態へ到達し、予算5で参照共有の性質を判定できた。初期候補数の積が機械整数を超える別のモデルでも、通常検査は一つに固定された初期状態に到達した。[rprob の差分試験](../rprob/tests/reference.rs)

## rprob の探索で fact が固定する設定値を選ぶ

エラーグラフでラベル表を `rel` に出し、`fact` で表と空の関係を固定した。以前の rprob は予算3で初期状態の `InitialErrorScope` が未確定だった。既存の `fact` と `init` の区別を保ち、設定値は `fact` の必須条件から先に束縛する。束縛済みの値の多重度と、設定全体がすべての条件を満たすことを確認する。

変更後は、予算3で操作なしの証拠が得られ、予算5で `ReusedErrorRemainsOneObject` が参照と rprob の双方で成立した。自由な設定を残した版と矛盾した版も用い、予算0・1・2・3・4・5・10の判定を比較した。比較用 `Compiled::new` は設定値を宣言から列挙する。[差分試験](../rprob/tests/reference.rs)

## 書き込める列がリテラルに限られるときだけ値域を絞る

Node.js の入れ子 I/O は、要素4種・最大長4で341通りの列を宣言する。実際に格納する値は空列と観測するコールバック列の2つ。モデルの型を変えず、rprob の通常検査と経路探索でこの列の符号化を絞る。すべての格納先が単一値の状態変数で、初期条件がリテラルに固定し、更新はリテラルか同じ列型の変数のコピーを選ぶことを変換前に確認する。性質にだけ現れる列リテラルも比較に必要なため含める。

入れ子 I/O 本体と分岐を加えた対照は、参照評価器と判定および経路を照合した。初期値が自由な列、列の操作引数、他の型に内包した列、計算で作る列はこの方式の対象外。全域が枠内に収まるモデルと、比較用の `Compiled::new` では全域を使う。[差分試験](../rprob/tests/reference.rs) · [Node.js の実行試験](../../tests/model-patterns/nested-io-batch.test.ts)

ソースを使う参照の経路と、生成 IR を使う rprob の経路は JSON がバイト一致した。同じモデルにバッチ処理の進行性を足した対照は、`with { weak drainIoBatch }` で成立し、`with {}` で初期状態に留まり続ける循環が見つかった。両方の判定が明示検査器と rprob で一致した。

## 自由な復旧チェックポイントを有限域内の番号で格納する

SQLite の復旧モデルは、341通りの順序付きキューと8通りの再試行回数の組を、初期状態の保存済みチェックポイントとして受け入れる。番号0を不在に割り当て、値を1から始まる番号で表す。列は長さごとの領域に分け、レコードは各フィールドの候補数を基数として組み合わせる。同じ型では番号の等値が値の等値になり、列の順序と重複を保持できる。値域のテーブルは作らず、探索が返した経路の値だけを復元する。

自由なチェックポイントと単一の列スロットについて、予算切れの境界と最短経路を参照検査器と比較した。チェックポイントの再試行回数を範囲外にする対照は、1手目の `Scope` 違反と範囲外の値を再現した。番号による表現は単項スロットとその値の比較・構築・コピーに適用する。補充モデルの大きな値型を取る操作引数や、列を変形する式は対応外のまま。[差分試験](../rprob/tests/reference.rs) · [SQLite の実行試験](../../tests/model-patterns/restored-queue.test.ts)

ソースからの参照経路と生成 IR からの rprob 経路は JSON がバイト一致した。固定のチェックポイントを `rel` と `fact` に移し、`restored in saved` を検査した対照も、両検査器が予算5で成立と判定した。

## 大きな有限値域から操作の引数を一件ずつ試す

補充する履歴は、341通りのバッチを最大2件並べた116,623通り。操作本体を一度だけ変換し、引数スロットを宣言順に一件ずつ束縛する。引数に依存しない先頭のガードで補充済みの状態を除外し、後続の条件は元の順で評価する。経路には引数の組の番号を保存し、再生時に実値へ戻す。

補充本体の最短経路は参照と一致した。遷移条件を反転した対照は、引数予算1,369で未確定、1,370で反例を返し、116,623で全探索が完了した。数値・履歴・真偽値が同じ呼び出しにある対照でも、引数を宣言順に復元した。`idealis-check witness --checker rprob --max-arguments N` で有限の問いの引数予算を指定できる。[差分試験](../rprob/tests/reference.rs) · [SQLite の再生](../../tests/model-patterns/refill-queue.test.ts)

ソースからの参照経路と生成 IR からの rprob 経路は JSON がバイト一致した。補充に進行性を足した対照は弱公平性付きで成立し、公平性を指定しない問いでは空の状態に留まる循環を返した。

## 再試行の列を回転し保存時に最大長を検査する

先頭の作業を末尾に移す操作を `append(tail(pending), at(pending, 0))` で表した。`some at(pending, 0)` は、添字が有効で `append` に渡る要素が1件だと示す。`len(pending) > 0` だけのガードでは、現行の型検査は添字の結果が1件だと推論できなかった。

列の演算はビットと番号の両方で同じ評価器を使う。途中で5件になる列は比較でき、長さ4の保存先に5件を書き込む操作は `Scope` 違反として記録する。重複のうち指定位置だけを消す例と、入れ子のバッチを値の等値で取り除く例を参照検査器と照合した。[モデル](../../examples/model-patterns/crash-recovery/rotate-queue.ideal) · [差分試験](../rprob/tests/reference.rs)

参照・明示・rprob は先頭を末尾へ移す性質の成立と、目的の並びへの1手での到達に一致した。生成 IR の経路も参照の JSON と一致した。SQLite では先頭の削除を省くと `[First, Second, Third, Second, First]` が残り、記録した ITF から同じ差分を再現できた。[SQLite の実行試験](../../tests/model-patterns/rotate-queue.test.ts)

## 保存済みレコードからキューと再試行回数を読み出す

2,728通りのチェックポイントを持つ再起動モデルで、`saved.pending` はキューを保ち、`saved.retries` はガードと減算に使う。rprob はレコードを表す番号から対象フィールドの桁だけを取り出す。入れ子の列は列を表す番号、再試行回数は整数のビットに戻す。`lone` のレコードが空ならフィールドも空になる。

残数0から再起動できるか、成功したら回数が1減って順序が保たれるかを参照検査器と照合した。ガードを外した対照は最初の再起動で負の回数を保存しようとし、`Scope` の経路にその値が出る。レコードの番号を維持したまま既存のフィールド構文を使う。[再起動モデル](../../examples/model-patterns/crash-recovery/restart-budget.ideal) · [差分試験](../rprob/tests/reference.rs)

生成 IR から得た rprob の経路はソースから得た参照の経路と JSON が一致した。取り出した列に `len` を適用する対照も両検査器で成立した。SQLite では残数7を6に減らすと一致し、減算を省くと1手目に差分が出た。ITF を保存して同じ差分を再現した。[SQLite の実行試験](../../tests/model-patterns/restored-queue.test.ts)

## 適用履歴からバッチの集合を作り内容で重複を判定する

適用履歴を列で保持し、`elements(applied)` で順序を捨てて適用済みの集合を作る。内側のバッチの順序は内容の一部であり、同じ先頭を持つ `[First, Second]` と `[First, Third]` は別の値。rprob は評価中に同じ型の値番号を並べ、重複を取り除いて集合の等値と所属を検査する。要素数と元の列の長さを照合すると、重複適用が分かる。

Idealis の構造値を保持する宣言は `one` と `lone` を使う。この題材では、適用順も観測するため列を状態に置き、判定でだけ集合を使った。和・差・積集合と、集合を `removeAll` に渡す対照を参照検査器と照合した。重複判定を省く故障は1手目に反例を返した。[モデル](../../examples/model-patterns/crash-recovery/deduplicate-batch.ideal) · [差分試験](../rprob/tests/reference.rs)

参照と rprob は両方のバッチを適用済みにするまでの最短経路が1手だと判定した。生成 IR から得た rprob の経路も参照の JSON と一致した。SQLite では再送・新しいバッチ・再送の順で照合し、先頭だけをキーにする対照が2手目で新しいバッチを落とすことを検出した。ITF から同じ差分を再現した。[SQLite の実行試験](../../tests/model-patterns/deduplicate-batch.test.ts)

## ワーカー別のチェックポイントを関係の行に保持する

`Worker -> lone Checkpoint` に各ワーカーのキューと再試行回数を保存する。rprob はキーの宣言順に値番号を並べ、空の行を0として混合基数でまとめる。1ワードに収まる範囲で、`worker.saved` による参照、`++` による上書き、`withoutKeys(saved, worker)` による削除を扱う。複数キーを選ぶ場合は値の一時集合を得る。全行に値を要求する `one` で行を削除すると宣言違反になる。

二人分を保存する最短経路は2手。削除対象を全ワーカーに広げると3手目で他方の行を失う。参照検査器と rprob の判定・経路を照合した。競合する行を持ちうる一般の和と、全行が1ワードに収まらない場合は、格納表現を広げる際の設計課題に残した。[モデル](../../examples/model-patterns/crash-recovery/worker-checkpoints.ideal) · [差分試験](../rprob/tests/reference.rs)

生成 IR からの rprob の経路は、ソースから得た参照の経路と JSON が一致した。SQLite の削除をキーで絞ると他方のチェックポイントは残り、削除条件を外すと3手目で差分が出た。保存した ITF からも再現した。[SQLite の実行試験](../../tests/model-patterns/worker-checkpoints.test.ts)

## 既存の TLA+ / Quint モデルの形を曲げずに書く（0166 PR 1）

既存の TLA+ と Quint のモデルを `.ideal` に書き直すと、idealis の制限のためにモデルの形を変える箇所が残った。構文を変えずに直せる4件を直した。どれも先に失敗する試験を書き、失敗を確認してから直した。[回帰試験](../idealis-check/tests/model_gaps.rs)

### 値の集合を状態と設定に持つ

`var items: set Key`（`variant Key = ImpKey | Imp(Nat)`）と `rel allowed: set Event`（`record Event { … }`）を受け付ける。以前は単項の関係でも整数以外の値には `one` か `lone` を求め、`a relation to Key holds one or lone value, not a set` を返していた。値の集合は整数の集合と同じく有限の値域の部分集合で、和・差・所属・`#` は個体の集合と同じ式で書く。

参照評価器・explicit・rprob が答える。SAT は値を扱わないので、従来の理由（`integer values: Alloy integers wrap at their bit width`、`records: no Alloy lowering of value semantics`、`sequences and payload variants have no Alloy lowering`）で `unsupported` を返す。IR を往復しても判定は変わらない。個体から値の集合への二項関係（`Run -> set Key`）は、引き続き型エラーとする。値の行を複数持つ格納は rprob の符号化と explicit の値域を広げる別の課題になるため。

### 取り込んだレコードをリテラルで作る

`import { Event } from "./types.ideal"` や `import "./types.ideal"` の後で、`Event { op: 1, who: 0 }` が `expected a name, got "{"` になった。合成はファイルの断片を結合するとき、取り込む側を先に置く。パーサーはリテラルを読む時点で宣言済みのレコードだけを知っていた。パーサーは読み始める前に、トークン列から `record` と `data` の宣言名とフィールド名を集める。宣言より前に書いたリテラルも、同じファイルのリテラルと同じ扱いになる。`export model` の部品の中のリテラルは、部品の断片が結合の最後に来るため以前から読めた。試験では回帰の確認として残す。

### 全原子を固定した関係を値として固定する

`rel seq: Run -> one Nat` と `fact { R1.seq = 1, R2.seq = 2, R3.seq = 3 }`（`scope Int = 0..12`）は、60 秒以内に終わらなかった。検査器は `Run × Int` の全部分集合を列挙してから `fact` で絞っていた。`enum` から始まる二項関係で、すべてのメンバー `A` に `A.r = e`（`e` は閉じた式）があれば、`r` を `A -> e` の和に固定する。`all x: S | x.r = e` を `S -> e` として固定した 0165 と同じ扱いで、`init` の同じ形にも適用する。固定は候補の選び方を変えるだけなので、`fact` と `init` は従来どおり検査する。同じメンバーを別の値に固定する矛盾は、設定なし（`empty`）のまま。一部のメンバーだけを固定した場合は、従来どおり列挙する。シグネチャの個体は名前で書けないため、全原子を名前で固定できるのは `enum` だけ。

変更後は、このモデルの参照評価器・explicit・rprob の判定が `--checker all` で1秒未満に返る。SAT は整数を扱わない理由で `unsupported` を返す。

### 固定した関係を参照する固定を値として固定する

`config c { base = 2, step = 2, days = 3, scope Int = 0..13 }` で `rel base` を固定し、`init { target = base }` と書いたモデルは、同じ定数を `derive` で書いたモデルより explicit が遅かった（0.24 秒と 0.03 秒、#244）。`target = base` の右辺は関係を参照するため閉じた式ではなく、TLA+ の `Init` が `r_target \in SUBSET 0..13`（2^14 個の候補）を列挙していた。`init { target = 2 }` に書き換えると 0.02 秒になり、固定した `rel` が状態変数として残ることの費用は小さかった。

`fixed_initial_values` で、固定済みの関係の名前をその値で置き換えた式が閉じていれば、固定として扱う。`fact`（と構成の固定）を不動点まで集め、その後で `init` を集める。`init` では、先に固定した `var` も置き換えの対象にする。固定は候補の選び方を変えるだけなので、`fact` と `init` の等式は従来どおり検査する。矛盾する固定は設定なし（`empty`）のまま。`rel` を TLA+ の定数（定義）として下ろす案は、状態変数の並びと反例の形を変えるため採らなかった。

変更後、explicit の作業量は 899,001 から 14,166 に減った（`derive` 版は 13,036、状態数はどちらも 22）。時間は 0.24 秒から 0.01 秒で、`derive` 版と同じ。参照評価器・explicit・rprob の判定と反例は変わらない。[回帰試験](tests/pinned_constants.rs)

### 二つの enum に同じメンバー名を使う

`enum Parent = Waiting | Done` と `enum Child = Running | Done` は `duplicate name Done` だった。TLA+ では文字列の値を複数の集合に入れるのが普通で、書き直すたびに片方の名前を変える必要があった。二つ以上の `enum` が宣言したメンバー名を許し、各使用箇所の期待する型で解決する。

- 期待する型が決まる箇所: 比較と所属の他方の辺（`p = Done`、`Done in finished`、量化変数との比較）、代入先の変数、レコードのフィールド、variant のペイロード、列の要素、集合演算の他方、join の関係の定義域、`if` の他方の分岐。
- 関係の対 `a -> b`（#240）: 期待する型が `A -> B` なら、左の辺は `A`、右の辺は `B` で解決する。`pc = pc ++ h -> Decide`、`seen + (h -> Decide)`、`seen - (h -> Decide)`、`H1 -> Decide in seen` が書ける。以前は対の中の名前に期待する型が渡らず、`h -> (Decide & Phase)` と書き換える必要があった。
- 期待する型に合う `enum` が一つでないとき（`some Done`、和の型で両方が当てはまる場合など）は型エラーにする。エラーには両方の `enum` 名を出し、どちらかの値を期待する場所（比較・代入・引数）に書くよう案内する。`Parent.Done` のような新しい修飾の構文は作らない。
- 検査済みモデルでは、共有したメンバーを `Parent_Done`・`Child_Done` という内部名の個体にする。原子の名前が一意のまま残るので、参照評価器・explicit・SAT・rprob、IR、各言語の生成コードを変えずに済む。反例や生成コードにはこの内部名が出る。ソースに内部名を直接書くと `unknown name` にする。内部名がほかの宣言と衝突した場合は、衝突した宣言の改名を促す `duplicate name` にする。
- メンバー名がシグネチャや関係など `enum` のメンバー以外の名前と重なる場合は、従来どおり `duplicate name`。量化変数や引数でこの名前を隠すことはできない（`shadows another name`）。

4つの検査器がこのモデルに答え、IR を往復しても判定は変わらない。

### `steps` と `action` を名前に使う（#241）

TLA+ のモデルは状態変数 `steps` やトレースのレコード `[action |-> "Read", handler |-> h]` を使う。どちらの語も予約語の一覧にあり、`var steps` と `record Event { action: Kind }` は `expected a name` だった。部品（`export model`）の中では `var steps` が読めたので、文脈によって扱いが食い違っていた。

二つの語を予約語から外した。`action` が宣言を始めるのはトップレベルの文の先頭だけで、`steps` が歩数の上限を意味するのは `scope` の中だけなので、他の位置では名前として読める。`scope` の中では `steps = n` を常に歩数の上限と読むため、`sig steps` は `scope steps = n` と区別できない。sig と entity の名前に `steps` を使うと、その理由を示す構文エラーにする。変数・フィールド・引数・enum のメンバーには使える。参照評価器・explicit・rprob・SAT の4つが `var steps` と `var action` のモデルに答える。[回帰試験](../idealis-check/tests/model_gaps.rs)

### 構成のあるモデルで実装の観測を検証する（#245）

`validate` と `observation-pair` は構成のあるモデルを拒否していた。`witness` と同じく `--config 名前` を取り、選んだ構成を下ろしたモデルで答える。

`validate` は、モデルのすべての不変条件を観測した状態の制約として使っていた。`expect violated` の罠の性質（`NoOverDelivery` など）を持つモデルでは、その性質を破る手順の再生が `outside the model: invariant NoOverDelivery` で止まった。`violated` の期待は、ある実行がその性質を破るという主張である。破る状態はモデルの内側なので、制約にすると主張の証拠を再生できない。

制約にする性質を次のように決めた。

- 制約にする: 期待（性質の `expect` に、選んだ構成の `expect` を重ねたもの）が `holds` の不変条件と遷移の性質。`fact`、`init`、`Scope`、`Declarations` は従来どおり常に制約にする。これらを破る状態は生成した Schema の値で書けないか、設定や初期状態として成り立たない。
- 制約にしない: 期待が `violated` の不変条件と遷移の性質、`reachable` の性質（期待が `reachable` でも `unreachable` でも）、時相の性質。時相の性質は有限の手順の上で判定できない。

`generate ir --config 名前` の IR は期待を落としていたため、IR から読んだモデルではすべての性質が `holds` を期待した。`validate` の制約と通常の検査の両方が、ソースと異なる結果になった。IR に任意の `expectations`（性質名から `holds`・`violated`・`reachable`・`unreachable`）を加え、読込時にソースと同じ規則で検査する（存在しない性質は `unknown property`、種類に合わない期待は `expects holds or violated, got …`）。期待のないモデルの IR は変わらない。`observation-pair` の探索は従来から不変条件で状態を刈らないので、`--config` 以外の変更はない。

[構成の試験](../idealis-check/tests/configs.rs) は、`frequency-cap.ideal` の構成 `naive` で、2つの処理系が同じ値を読んでから配信して `served = 2` になる手順を `validate` に渡す。ソースからも IR からも受け付ける。`holds` を期待する不変条件や遷移の性質を足すと、同じ手順を `outside the model` で拒否する。遷移の性質を構成で `violated` にすると、再び受け付ける。

### 状態から計算した値を値の集合に加える（#243）

`items = items + Imp(attempts + 1)` のように、状態から計算したペイロードを値の集合に加えると、rprob だけが `a value expression is outside the finite atom fragment` で `unsupported` を返した。参照評価器と explicit は答えていた。リテラルのペイロード（`Imp(1)`）と引数のペイロード（`guard { n = attempts + 1 }`）は rprob も答えた。和の式は値を保存する経路（計算した整数を範囲検査付きで符号化する経路）を通らず、ペイロードを読み取り用の集合式として変換していたため。

rprob は、保存する値の和に計算したペイロードやフィールドが現れるとき、和の両辺を保存の経路で変換する。和のすべての値が保存されるので、範囲外のペイロードは単一値の代入と同じく `Scope` の違反になり、ほかの問いの `holds` と `unreachable` は `unknown` になる。参照評価器も保存した値の範囲を検査するので、同じ判定になる。

差・積集合・条件式の中の計算したペイロード（`items - Imp(attempts + 1)`、`Imp(attempts + 1) in items`）は rprob では引き続き対象外とし、`a computed Imp payload is supported only in a value an assignment stores`（レコードでは `a computed Entry.n is …`）を返す。これらの値は保存されないので、参照評価器ではスコープ外の値でも合法な中間値になる。ビットの符号化にはスコープ外の値がなく、空集合として扱うと等値や `no` の判定を誤る。リテラル・引数・状態変数そのもののペイロードは従来どおり答える。

再現モデルで `NoDoubleCount` が3つの検査器で `violated` になり、範囲を外れる変形（`Imp(attempts + 2)`、`scope Int = 0..2`）では3つとも範囲内の到達を `reachable`、範囲外が必要な問いを `unknown` と答える。[回帰試験](../idealis-check/tests/model_gaps.rs)

### 固定した値の型が上限を超えても explicit で検査する（#262）

記録したトレースを `rel trace: one Trace` に構成で固定して再生するモデル（`enum Handler` 3値、`enum Action` 2値、`record Event { action, handler }`、`sequence Trace = Event, max = 4`）で、explicit だけが `Trace exceeds the TLA+ value materialization limit` を返した。`Trace` は1,555値・1値13ノードで、上限の16,384ノードを超える。参照評価器と rprob は `complete` で答えていた。`tla_supports` が宣言されたすべての値型に上限を課していたため。

explicit が値域全体を並べる型だけに上限を課す。並べるのは次の型と、それらが含む値型。

- 操作と時相の性質の引数の型、値域を式で与えない量化と `select` の型、式に書いた値型の名前。
- 固定していない `rel` の型（`Init` が候補を並べる）と、二項関係の定義域（`T_r` が各キーの多重度を調べる）。
- `var` の型。`init` で値を固定しても、`InScope` と `TypeOK` が各状態で値域との包含を調べる。列と variant の値域は写像の集合 `{<<q1, …>> : …}` なので、rtlc はこの包含のたびに値域を並べる。`var log: one Trace`（1,727,605値）のモデルでは、参照評価器が 0.25 秒で探索を終えたのに対して、explicit は 207 秒かけて作業予算を使い切った。
- `where` で絞り込んだレコードと、それを含む型。`T_r` が関係を絞り込んだ値域と比べる。

固定した `rel` の値域の検査（`r_trace \subseteq D_trace`）も同じ理由で値域を並べる。上限を超える型には構造で所属を調べる演算子 `m_T` を作り、固定した値をこれで検査する。レコードはフィールドごと、列は長さと各要素、variant はタグとペイロードを、それぞれの型で調べる。上限内の型は従来どおり値域との包含で調べるので、既存のモデルの TLA+ は変わらない。値域を並べない包含を rtlc に加える案は、検査器の意味論を変える範囲が広いため採らなかった。

再現モデルの2構成・3問で、explicit が参照評価器と同じ判定を `complete` で返す（0.03 秒）。要素を36値に広げた `Trace`（1,727,605値）も 0.03 秒で答える。`m_T` の代わりに包含で調べると同じモデルで 14.8 秒かかった。固定した値に範囲外の整数を入れた変形では、参照評価器と explicit がともに `empty` を返す。`m_T` を常に真にすると、この変形と variant の列の変形で試験が失敗する。引数・固定していない `rel`・`var` に同じ型を使うと、explicit は従来の理由で `unsupported` を返す。[回帰試験](../idealis-check/tests/pinned_values.rs)

### 個体数の変わる sig に名前付きの個体を置く（#276）

TLA+ では `CONSTANTS Handlers` の大きさを cfg ごとに変え、トレースではその一部を `h1` のように名指しする。`enum` は名前を持つが個体数が決まっており、`sig` は個体数を変えられるが個体に名前がない。そのため `enum Handler = H1 | H2 | H3` を最大の大きさで書き、使う個体を `rel handlers: set Handler` で構成ごとに固定していた。各操作に `h in handlers` のガードが要り、使わない個体の関数値も状態に残る。

`sig Handler { H1, H2 }` で sig に名前付きの個体を置く。

- 名前付きの個体は sig の先頭の個体で、宣言の順に並ぶ。`scope Handler = 3` は名前付きの2個と名前のない1個。`scope` が名前の数より小さいと型エラー（`scope Handler = 1 is below its 2 named members H1, H2`）。`scope` を書かなければ、モデルでも構成でも名前付きの個体だけになる。名前が8個以上なら、明示した `scope` の上限と同じ `size 8 outside 1..=7` の構文エラー（どの `scope` も名前の数より小さくできないため）。
- 個体の名前: 名前付きの個体はその名前、名前のない個体は `{sig}{n}`。`n` は0から数え、どれかの sig の名前付きの個体が使う名前を飛ばす（`sig H { H1 }` の `scope H = 3` は `H1`・`H0`・`H2`）。この名前を反例・witness・`validate` の要求と応答・生成コードの JSON（Schema の `enum`、TypeScript・Rust・Go・MoonBit の符号化）・explicit 向けの TLA+ の文字列に使う。
- 名前は `enum` のメンバーと同じ規則で解決する（`Model::member` が sig を返す）。式・`includes` の実引数・構成の固定・レコードのフィールドに書ける。ほかの宣言や `enum` のメンバーと同じ名前は `duplicate name`。`enum` 同士の共有メンバーの仕組みは sig には広げない。
- 構成のメンバーごとの固定（`H1.r = v`）は `enum` から始まる関係に限り、sig から始まる関係では `a per-member pin needs a member of Handler` のエラーになる。名前のない個体を固定する書き方がないため。関係全体の固定（`r = H1 -> v + …`）は書ける。
- `export model` の中には型（`sig`・`enum` など）を書けない。`sig is not allowed inside export model; declare it at the top level with export sig` のエラーにする。部品の中の型は名前空間に入らず、インスタンスごとに同じ名前で宣言し直されるため、以前から `J1 must be declared in its own namespace` や `duplicate name` で失敗していた。インスタンスごとに型を改名すると、ポートでつなぐインスタンス間で別の型になる。型は最上位で `export` して共有する。

表現を選ぶため、各検査器の個体の表し方を確かめた。参照評価器と rprob は sig の個体を連番の id で、`enum` のメンバーを名前から id への表で持つ。explicit 向けの TLA+ は sig の個体を文字列 `"Handler0"`、`enum` のメンバーを `"Enum.Member"` にする。SAT 向けの Alloy は sig を `sig s_Handler`、`enum` を `abstract sig` と `one sig e_M extends` にする。IR・生成コード（JSON の `"Handler0"`）・反例は位置の名前を使う。

名前付きの個体は sig の先頭の個体にした。参照評価器と rprob は名前の表に `H1 → Handler の先頭の id` を足し、TLA+ は `H1` を `{"H1"}` に写す。Alloy は `one sig e_H1, e_H2 extends s_Handler {}` を加える（Alloy の `one sig H1 extends Handler` と同じ）。

最初の版（#279）は名前付きの個体の名前を位置の名前（`H1` は `Handler0`）にしていた。`sig H { H1 }` の `scope H = 2` では、モデルの `H1` は個体 `H0` で、名前のない個体の名前が `H1` になる。`some cur - H1` の witness は `"cur":"H1"` を出し、`validate` は `"h":"H1"` を名前のない個体として受け付けた。TLA+ 風の `sig Handler { Handler1, Handler2 }` で自然に起きる。そのため、個体の名前を一つの関数（`Model::sig_atom_names`）で決め、すべての出力と読み取りがそれを使うようにした。名前付きの個体のない sig の名前は従来どおり `{sig}{n}` で、生成コードも変わらない。

和の型 `type Handler = HandlerNamed + HandlerRest`（`enum` と名前のない sig）に下ろす案は採らなかった。名前のない個体が0個の構成で空の sig が要り（scope は1以上）、sig が別の和に属せなくなり（和の入れ子はない）、内部の型名が反例と生成コードに出る。

対称性の削減を使う検査器は SAT だけで、explicit 向けの TLA+ は `SYMMETRY` を出さない。ralloy の列挙は `extends` の子 sig を個体を区別する集合として扱い、SAT の lex-leader は子 sig の所属も変数として比べるので、`e_H1` の個体を名前のない個体と入れ替えない。

試験では、名前付きの sig のモデルと、`enum` を最大の大きさにして構成で使う個体を固定するモデルが、`scope` 2 と 3 の2構成・8問で参照評価器・explicit・rprob の判定・網羅・深さが一致する。レコードを除いた版では SAT も参照評価器と同じ判定を返し、`scope` 3 で `H1`・`H2`・名前のない個体のそれぞれが最初に読まれる状態に到達する。部品（`export model`）と根のモデルが、取り込んだ `export sig Handler { H1, H2 }` の個体を使う構成も答える。IR は `sig_members` を往復する。[回帰試験](../idealis-check/tests/named_members.rs)

### 構成ごとに検査する性質を選ぶ（#283）

構成は範囲と固定を変えられたが、性質はすべての構成で検査した。一つの構成の仮定の下でだけ成り立つ性質は、ほかの構成で `expect violated` と書くしかなかった。この書き方では「この構成の仮定の外なので検査しない」と「失敗するはず」が同じ `violated` になり、その構成で本当に破れても期待どおりとして通る。TLC の `.cfg` は実行ごとに検査する不変条件を挙げるので、複数の `.cfg` から訳したモデルはこの区別を保てなかった。

構成に `checks { 性質, … }` を書けるようにした。

- 既定: `checks` のない構成は、これまでどおりすべての性質を検査する。
- 選択: `checks` のある構成は、挙げた性質だけを検査する。ほかの性質は、選択に応じた各検査器（`auto` なら1つ、`all` なら答えられるすべて、名前を指定すればその検査器）が `verdict: "skipped"`、`detail: "not selected by config 名前"`、`coverage: {"kind": "none"}` を返す。検査器は何も実行しない。答えられない検査器は、選ぶ構成と同じく `unsupported` に残る。答えられる検査器が一つもない問い（`--checker sat` の時相の性質など）を `--question X` で明示すると、`checks` のないモデルと同じく `no checker answers X` の誤り（終了コード2）で、`X is also not selected by config 名前` を書き添える。`--question` のない実行では、そのような選ばない問いは実行を失敗させない（#304 の見直し）。答えのない報告（`answers` が空、`unsupported` に答えられない検査器）を出し、標準エラーに `構成: X: not checked: not selected by config 名前` を書き、終了コードは検査する性質だけで決まる。検査しない性質のために、検査する性質の答えまで失われていたため。最初の版は答えられない検査器も `skipped` にしていたため、同じ指定が選ぶ構成では終了コード2、選ばない構成では3になり、`unsupported` の一覧も消えていた。
- `skipped` は判定ではない。確定した判定・合格・失敗のどれにも数えず、二つの答えの食い違いにもならない。選ばない性質には期待がなく（`Model::expected` が `None`）、終了コードの判定と `validate` の制約から外れる。モデル全体の `expect`（性質に書いたもの）は、選ばない構成では取り除く。
- 区切り: `checks { … }` はほかの項目（固定・`scope`）とコンマで区切る（`separate checks { … } from the other items with a comma`）。固定の前にも `scope` の後にも書ける。
- 書ける名前: `invariant`・`reachable`・`transition`・`deadlock`・時相の性質。部品の性質はインスタンスを通して `east.Inv` と書く（構成のモデルが `east_Inv` に書き換える）。存在しない名前、同じ名前の重複、空の `checks {}` は誤り。`Declarations` はすべての構成で検査するので、書くと誤りにする。`when … includes` の選択肢（#275）が作る操作の名前（`step_up` など）は性質ではないので、書くと `unknown property`。`deadlock` コマンドの `--unless` で与える問いは性質ではないので、`checks` の影響を受けない。
- `expect` との関係: 構成の `expect` が選ばない性質を挙げると誤り（`expect names X, which checks does not select`）。
- 明示した問い: `--question X` で X を選ばない構成は `skipped` を返し、誤りにしない。ほかの構成が X を検査すれば、その答えで終了コードが決まる。

すべての問いが `skipped` の実行（`--config` で選んだ構成が X を選ばない `--question X` など）は、何も検査していない。合格の終了コード0で黙って終えないように、標準エラーに `構成: 性質: not checked: not selected by config 名前` と `nothing was checked` を書き、確定した判定がないときの終了コード3で終える。`--expect` を付けた実行も同じ。`--question` のない実行は `Declarations` を必ず検査するので、すべてが `skipped` にはならない。

`Model::configured` は選択を `Model::selection`（構成名と性質の集合）に移す。`generate ir --config 名前` は任意の `selection`（`config` と `checks`）を書き、読込時に存在しない性質・重複・`Declarations` をソースと同じ文で拒否する。選択を持つモデルの Alloy の下ろし（`to_alloy`）は選ばない性質のコマンドを出さず、TLA+ の下ろし（`to_tla`・`to_tla_temporal_witness`）は選ばない性質を `X is not checked: not selected by config 名前` で拒否する。IR の `expectations` が選ばない性質を挙げると、ソースと同じく誤りにする。選択のないモデルの IR は変わらない。生成コードのうち性質を扱うのは IR だけで、`generate rust --config 名前` の `conformance()` は `configured` を通して選択を持つ。`capabilities` は選ばない問いの各検査器を `"status": "skipped"`、`rprobWitness` も `skipped` にする。`witness` は探索せずに `"verdict": "skipped"` を返し、`checker-request` と `checker-verify` は選ばない問いを拒否する。`coverage` は操作の到達を報告して性質を扱わず、構成のあるモデルも従来どおり受け付けないので変えない。`traceability` は構成のあるモデルを読まないが、`skipped` の証拠を受け取った場合は `matched` にせず `unknown` にする。`spec-check` はモデルを `.ideal` のソースとして構成を下ろさずに読み、選択を持つモデルに出会わない（IR の JSON は読込の誤り D2）ので、主張とモデルの期待の照合（D4）は選択で省かれない。

検査器は、選ぶ性質と問いそのものだけを残したモデル（`Model::asking`）で対応を判定して答える。`capabilities` と `witness` も同じ。最初の版はモデル全体で判定したため、rprob が下ろせない性質（状態から計算したペイロードを集合の所属に書く `invariant B` など）を選ばない構成でも、選んだ `A` が rprob では `unsupported` になった。rprob はモデルの性質をまとめて評価するので、選ばない性質の評価も省く。選択は `validate_checked` でも検査し、API から組み立てたモデルの空の選択・存在しない性質・`Declarations` をソースと IR と同じ文で拒否する。

`skipped` を新しい判定の値にした。`unknown` にする案は採らなかった。`unknown` は探索が終わらなかったことを表し、検査を試みていない問いと区別できない。答えを省く案も採らなかった。省くと「この構成では検査しない」ことが出力に残らず、検査器ごとの行を構成の間で比べられない。`coverage` には `none` を加えた。検査器の宣言した `complete` を付けると、検査していない答えが完全な探索の結果に見える。

`fixtures/configs/selected-checks.ideal` の構成 `naive` は `NoOverDelivery` を `expect violated` にする代わりに選ばず、`BoundedOverDelivery`・`Delivered`・`CountsOne` だけを検査する。`checks` を消したモデルと比べ、選んだ性質の答え（判定・深さ・網羅度）は検査器ごとに一致する。[回帰試験](../idealis-check/tests/config_checks.rs)

### 既定では検査しない性質（#304）

#283 の `checks` は検査する性質を挙げる。一つの構成でだけ検査したい性質があると、ほかのすべての構成に残りの性質を並べることになる。性質を一つ足すたびにすべての一覧を直し、実際のモデルでは同じ一覧を4つの構成に書いていた。

性質に `unchecked` を付けられるようにした（`unchecked invariant Note { x = 0 }`）。

- 検査する場所: `unchecked` の性質は、`checks { … }` がその性質を挙げる構成だけが検査する。
- それ以外: 構成のない実行、`checks` のない構成、挙げない `checks` の構成では、#283 の選ばない性質と同じく `skipped` を返し、性質の `expect` を使わない。理由（`detail`）は `checks` のある構成では #283 と同じ `not selected by config 名前`、ほかでは `unchecked, and no config's checks names it`。
- 印のない性質: これまでどおり。
- 付けられる性質: `checks` が挙げられるすべての種類（`invariant`・`reachable`・`transition`・`eventually`（`eventually always` を含む）・`leads_to`・`deadlock`）。`rule` の中の性質にも付けられ、部品の中の性質はインスタンスを通して `checks { east.Note }` で選ぶ。
- 誤り: 性質でない宣言や単独の `unchecked` は、印の位置で `unchecked marks a property (…), not "var"` の構文エラーにする。`checks` のない構成の `expect` が `unchecked` の性質を挙げると、#283 の選ばない性質への `expect` と同じく誤り。
- 明示した問い: 選ぶ構成なしの `--question Note` は、#283 の選ばない問いと同じく `skipped` を返す。すべての答えが `skipped` なら `nothing was checked` と終了コード3。

`unchecked` は予約語にしない。文の先頭でだけ印として読み、性質の宣言が続かなければ誤りにする（関係や操作の名前には使える）。`Model::unchecked` が印の付いた性質の集合を持ち、`Model::skipped` は選択（`Model::selection`）があればそれだけで、なければ印で決める。そのため選択や期待、`Model::asking` による対応の判定、`capabilities`・`witness`・`checker-request`、Alloy と TLA+ の下ろしは #283 の経路をそのまま使う。`Model::asking` は選択のないモデルでも検査しない性質を外すので、rprob が下ろせない `unchecked` の性質があっても、検査する性質を rprob が答える。IR は任意の `unchecked`（性質名の一覧）を持ち、読込時に存在しない性質と重複を拒否する。`unchecked` のない古い IR はすべての性質を検査する。構成のないモデルの IR は、使わない `expect` を `expectations` に書かない（読込時に検査しない性質への期待は誤りになるため）。

PR #308 の見直しで次を直した。

- `rule` の中: 仕様の検査（`spec-check`・`traceability`）がモデルの `rule` を読む経路は印を知らず、最初の性質に印があると `a rule holds only properties, not "unchecked"` で止まった。印を読む処理（`unchecked_marker`）と性質の始まりの判定（`property_starts`）を本体のパーサーと共有する。印の付いた性質の主張は、ほかの `skipped` と同じく `unknown`（証拠なし）になる。
- 列挙の最後のメンバー: `enum Post = P1 | unchecked` の次の行に `invariant A` があると、メンバーが消えて `A` に印が付いた。最初の修正では、宣言を始める語でも次の宣言が続けばメンバーとして読む既存の規則に `unchecked` を従わせたが、これでは `enum Post = P1 | P2 |`（末尾の `|`）の直後の `unchecked invariant A` で `unchecked` がメンバーになり、印が黙って消えた。どちらもトークン列は同じなので、行で決める。`|` の後の `unchecked` は、同じ行に性質の宣言（`invariant`・`reachable`・`transition`・`eventually`・`leads_to`・`deadlock`）が続けば印で、列挙はそこで終わる。行がそこで終われば、次の宣言が続いてもメンバーとして読む（既存の規則）。パーサーはソースの改行の位置を持ち、トークンの位置と比べる。`scope …,`（末尾のコンマ）の後の `unchecked invariant` は性質として読む。
- モデル全体のコマンド: `coverage`・`branches`・`dead-code`・`deadlock`・`explain` は、参照評価器でモデル全体を探索するとき検査しない性質まで評価していた。評価できない量化を持つ `unchecked` の性質があると `unknown`（終了コード3）になった。これらのコマンドは検査しない性質（#283 の選ばない性質を含む）を外したモデル（`Model::asking`）を使い、その性質を消したモデルと同じ出力になる。`deadlock --unless` が名前を挙げるデッドロックの性質は残す。
- 答えられない検査器: `--checker reference` のように、選んだ検査器が検査しない性質に答えられないと、実行全体が `no checker answers` の誤りになり、検査する性質の答えも出なかった。`--question` のない実行では、その性質を答えのない報告にして、終了コードを検査する性質だけで決める（#283 の選択にも同じく適用した）。

ほかに三つの案を比べた。モデル全体の既定の `checks` を書く案は、既定を上書きする構成と既定に従う構成の区別が要り、性質を足すときに既定の一覧を直す手間は残る。構成ごとに外す性質（`skips { … }`）を書く案は、外す性質が一つでも、それを検査しないすべての構成に書く。構成が別の構成を継承する案は、#283 の選択を継承の規則で合成する仕組みが要り、性質の宣言を見ても検査される構成が分からない。印は性質の宣言の横に書けて、ほかの構成を直さずに済むので、印を採った。

`fixtures/configs/unchecked.ideal` は #304 のモデルから構成の `checks` を消し、`Note` に印を付けて、構成 `note` だけが `Note` を検査する。構成 `a`・`b`・`c` の答えは `Note` を消したモデルと、`note` の答えは印を消したモデルと、`--checker all` で検査器ごとに一致する。[回帰試験](../idealis-check/tests/unchecked.rs) · [構文の試験](../idealis-syntax/tests/unchecked.rs)

### TLA+ の CHOOSE を `choose` で書く（#320）

TLA+ の `CHOOSE x \in S : P(x)` は決まった要素を1つ選ぶ。.ideal には対応する式がなかった。候補を操作の引数にして `guard` で絞る回避策は、1つの状態から全候補に到達するので過大に近似する。入札が同点のとき勝者を選ぶ再現モデルでは、`TieToP1` と `TieToP2` の両方に到達していた。

`choose(x: S)` と `choose(x: S | P)` を加えた。値は `S`（述語つきなら `select(x: S | P)`）の要素1つで、状態の決定的な関数になる。

- 選ぶ要素: atom は `Model::sort_atoms` の順で最初のもの。sig は名前付きの個体を宣言順に先に置き、続いて名前のない個体。enum はメンバーの宣言順で、`Bool` は `false | true` なので `false` が先。和の sort は子の宣言順。整数は最小の数。TLA+ は選ぶ要素を決めないので、性質はどの要素が選ばれるかに依存させない。
- 空集合: 評価エラーで、TLC と同じ（tla-ts の `createNoChoiceError`）。エラーを `holds`・`unreachable` に読み替えない。
  - 判定の規則: 検査器は状態を生成した時点で性質を調べる。rtlc はそうしており、参照評価器はエラーで止まる時点で、生成済みでまだ調べていない状態を調べてから止まる。`fact`・`init`・ガード・更新でエラーが起きると探索はそこで止まり、それまでに生成した状態の反例と到達だけを確定の判定とする。ほかの問いは `error`（`detail` にエラー）になる。性質の式で起きたエラーは、その性質だけを `error` にする。`deadlock` の `unless` は、どの操作も有効でない状態でだけ評価する。
  - 生成の順: 状態は幅優先で、1つの状態からは操作の宣言順、引数は sig の順に生成する。TLC は集合を名前の順にたどるので、`choose` を含む操作の引数は TLA+ でも宣言順の列でたどる（`\E i \in 1..n : LET p == <<…>>[i] IN …`）。参照評価器は構成（静的な関係の値）を1つずつ探索し、TLC はすべての構成の初期状態を1つの探索で扱う。そのため構成や初期状態の生成中に起きたエラーでは、2つの検査器が調べ終えた状態が異なることがある。評価エラーの `error` と完全な探索の確定した判定が並んだら、`--checker all` はこれを不一致（`disagreement`）として報告する。
  - 報告: `witness` と `observation-pair` は `error`、`dead-code` と `coverage` は `evaluation_error` の診断、`explain` は探索の中断として報告する。`checker-verify` は、性質の式や途中の操作が評価できない反例や lasso を検証済みにしない。法則の例（`law-check`）では、評価できない性質は真偽を持たない。
- explicit: TLC の `CHOOSE` は固定だが最小とは限らない要素を選ぶ（tla-ts の `getChoiceElements` は正規化した順に最初に述語を満たす要素を返す）。atom は宣言順の列 `order` で最小の位置を `CHOOSE i \in 1..n : order[i] \in S /\ \A j \in 1..n : j < i => order[j] \notin S` で選ぶ。整数は `CHOOSE c \in S : \A w \in S : c <= w` で選ぶ。述語を満たす要素は1つなので、rtlc の CHOOSE の走査順に依存しない。空集合では rtlc も `CHOOSE: no element of the domain satisfied the predicate` で止まる。`choose` を含む操作はガードを更新より先に書き、ガードが偽のときに評価しない。
- rprob と SAT: 評価エラーを報告できないので、型検査器がガードの `some S` などから空でないと分かる集合だけを変換する。それ以外は `choose from a set not shown nonempty` で対応外と答える。rprob は atom を sort の順に調べて、先の atom が `S` にない atom を選び、整数は `min` と同じ変換を使う。SAT は sort ごとに狭義の全順序 `World.o_T` を置き、名前付きの個体を宣言順で先頭に固定して、`S - S.o_T` を選ぶ。名前のない個体はほかの検査器でも区別されないので、どの順序を選んでも判定は変わらない。和の sort と整数の `choose` は SAT の対応外。
- 型: `S` は atom か整数の集合で、レコード・列・variant は型エラー。結果は値1つなので、算術や `one` の変数への代入にそのまま使える。
- 名前: `choose(名前:` の形だけを演算子として読む。コーパスの `behavior choose(request: Request)` のような名前はそのまま使える。
- IR: `{"op": "choose", "of": …}` を運び、述語つきの形は `of` に `select` を持つ。版は1のまま。要素の sort と空でないかは、読み戻した型検査で求め直す。

再現モデルで `TieToP1` は到達し、`TieToP2` は到達しない（参照評価器と explicit）。宣言順と名前の順が逆のモデル（`sig Person { Zed, Amy }`、`enum Level = Zero | Alpha`）、`Bool`、ガードで空でない集合のモデルでは、4つの検査器が同じ判定を返す。和の sort の順は、対応する3つの検査器で一致する。エラーより前に反例を生成するモデル（`order-*.ideal`）と、名前の順では先に反例を生成するモデル（`order-arguments.ideal`）では、参照評価器と explicit の判定が一致する。TLA+ の述語を最大の位置に変えると、最初の19件のうち6件の試験が失敗する。[回帰試験](../idealis-check/tests/choose.rs) · [固定入力](../../fixtures/choose)

### キー1つの行を置き換える（#318）

TLA+ の `[f EXCEPT ![k] = S]` は、集合値の関数のキー1つの行を置き換える。.ideal には対応する書き方がなく、モデルは `snap = (snap - w -> Worker) + w -> current` と書いていた。短い `snap ++ w -> current` は同じに見えるが、`current` が空だと右辺にキー `w` の行がないので古い行が残る。再現モデルでは、`++` の版で `ReadCopiesCurrent` が破れ、書き下した版では成り立つ。

更新の文に `r[k] = e` を加えた。`k` の行をすべて除き、`k -> e` を加える。`e` が空なら `k` の行は消える。

- 綴り: 式の中の `名前[…]` は列のリテラル（`Log[a, b]`）だが、更新の文の左辺で変数名の次に `[` を置く構文はなかった（`=` を期待する構文エラーだった）。左辺は変数名で列の sort ではないので、列のリテラルと読み違えない。プライム付きの旧形式 `x' = …` には加えない。式の中で行を読む `r[k]` は加えない。列のリテラルと衝突し、`k.r` で読める。
- 意味: 型検査で `withoutKeys(r, k) + k -> e` に置き換える。参照評価器・explicit・rprob・SAT は置き換えた式を受け取るので、新しい変換を持たない。TLA+ では関係を対の集合で表し、関数ではないので、`EXCEPT` ではなく `withoutKeys` の集合の形（`{row \in r : row[1] \notin k} \cup …`）に写す。IR も置き換えた式を運び、版は変えない。
- キー: 値1つ（引数、名前付きの個体、ガードの `one`・`some` で1つと分かる値など）でなければ型エラー。空のキーは何も置き換えず、複数のキーはどの行かが読み取れないため。キーの集合の行を置き換えるときは `withoutKeys(r, keys) + keys -> e` と書く。関係は2列までなので、キーを2つ並べる `r[a, b] = e` は構文エラー。
- 型: `r` は二項関係で、`e` は `r` の値の sort の集合。集合の変数への `s[k] = …` は型エラー。
- 書き込み: `r[k] = …` は `r` への代入1つと数える。同じ更新で `r[k] = …` を2回書くか、`r[k] = …` と `r = …` を両方書くと、従来どおり `assigned twice`（条件付き更新の同じ腕なら `duplicate update`）の誤り。
- 更新の分岐: 右辺の `if … then … else …` は更新の分岐として `branches`・`coverage` に出る。置き換えた式では積の右辺に入るので、式の中の条件と同じ扱いになり、`expect unreachable` は付けられない。

#### `r ++ k -> e` を拒否する

`++` は右辺に現れるキーの行だけを置き換える（「二つのタブが同じ設定を保存する」）。`e` が空なら右辺にキー `k` の行がなく、`k` の古い行が残る。行の置き換えと読み違えても検査は何も言わない。

`r ++ k -> e`（右辺が和なら各項）で、`e` が空でないと型検査器が示せなければ型エラーにし、`r[k] = e` を案内する。空でないと示せるのは、値1つの式（引数、名前付きの個体、`c.used + 1` など）、すべての構成で個体のある sort 全体と enum、ガードや `if { some e }` で空でないと分かる値。右辺が関係の式（`r ++ s`）なら、どのキーを置き換えるかが右辺の行で決まるので拒否しない。

- 誤りか警告か: idealis には型検査の警告を出す経路がない（`text-lint` の行幅の警告は字句の検査）。そのため誤りにした。
- 多重度: `set` に限らず、`lone`・`one` の関係でも拒否する。`e` が空なら、`++` は古い行を残し、行の置き換えは行を消す（`one` なら `Declarations` の違反になる）。どの多重度でも意味が異なる。
- コーパス: 追跡している `.ideal`・`.model` のうち11ファイルが拒否された。`examples/model-patterns` の8ファイルと、`evals/experiments/ideal-clarity/quiz` の semaphore の3ファイル。すべて `r[k] = e` に書き換えた。`async-context-queue.ideal` は、キー `at(queue, 0)` が値1つと分かるように、ガード `len(queue) > 0` を同じ意味の `some at(queue, 0)` に変えた。書き換えた11ファイルの判定を `evals/runs/0284-sat-steps-baseline` と比べると、確定した判定は変わらない。`partition-snapshot.ideal` の `BufferContainsOnlyFutureRows` だけ、SAT が作業量の予算切れの `unknown` から `holds` になった。書き換える前のモデルを main の SAT で検査しても `unknown` なので、`++` の変換より `withoutKeys` と和の変換のほうが SAT の作業が少ないためと考えられる。

再現モデル（`snapshot.ideal`）では、`r[k] = e` の版と書き下した版で `ReadCopiesCurrent` が成り立ち、`if { some current } then snap ++ w -> current else snap` と書いた `++` の版で破れる。4つの検査器が同じ判定を返す。`r[k] = e` と書き下した更新を並べたモデル（`same-state.ideal`）では、2つの状態が常に等しい。[構文の試験](../idealis-syntax/tests/row_assignment.rs) · [回帰試験](../idealis-check/tests/row_assignment.rs) · [固定入力](../../fixtures/row-assignment)

## モデルソースの説明

モデルとコンポーネント本体の説明は、その `.ideal` ソースに `description = { en: """...""", ja: "..." }` と書く。言語マップと複数行文字列は既存の `entity` の説明と同じ構文を使う。合成時は宣言位置から元のファイルに戻し、同じコンポーネントを複数インスタンス化しても本文を共有できる。検査器に渡す IR は説明を持たせず、ソースを表示するツールには `source-view` で IR と説明を並べて返す。

## ドメイン仕様をモデルと実装につなぐ

用語、ルール、境界コンテキスト、実装とテストの参照は `specification` に書く。合成プロジェクトは `specification` のパスから用語と境界を解決する。モデルの `term #id for Declaration` が用語と宣言を結び、ルールの `claim` が性質と期待判定を指す。Studio の「設計」では、境界コンテキストから用語、状態と操作、検査、実装・テストをたどれる。実装とモデルの照合では観測を ITF から再生する。[仕様の書き方](../../docs/specification.md) · [microblog の実例](../../examples/model-patterns/worker-microblog/model.spec.ideal)

プロジェクトが境界を JSON で直接宣言する場合は `domains[].contexts` に構成要素を割り当てる。`domains[].models` は同名の境界コンテキスト一つとして読む。コンポーネントの状態所有権と境界間のデータの流れはポート接続で決まる。

### 翻訳の必須条件はプロジェクトで決める

`name`・`description`・`text` は言語マップで書く。仕様にも単一言語や
`"pt-BR"` のようなタグを使える。タグを省いた文字列は共有表記として保持する。
プロジェクトの `localization.required` が翻訳必須の言語を決める。Studio は
選択言語、共有表記、`localization.fallback` の順に表示を解決する。別言語に
フォールバックしたときは、選択言語の訳がないことを表示する。これで日本語だけの
草稿と、日英の記述を必須にするプロジェクトを同じ構文で扱える。
両方を書くときは `en`、`ja` の順に置く。既定の表示とフォールバックもこの順にする。

### モデルから境界コンテキストを逆引きする

仕様の `domain` / `context` が所属と説明を定義する。名前付き構成要素の
`belongs_to "domain-id" "context-id"` は期待する所属を宣言する。合成時に
両方の ID を照合するので、コンテキストが別ドメインへ移動した場合も検出できる。
所属を特定のコンテキストに固定しない再利用モデルでは、この宣言を省略できる。

### 長い本文を行ごとに書く

連続する `#|` 行を一つの文字列にする。行頭のインデントとマーカー直後の
任意の空白一つを除き、改行を保持する。言語マップでは次の言語キーを
新しい行に書ける。本文が 140 文字を超えた行は、URL 部分を数えずに
折り返しを警告する。警告があっても仕様を読める。

### 分割した仕様と境界間の検査

`import { #id } from "./file.ideal"` で名前を指定して取り込む。ID はファイル名に
依存しない。名前解決は宣言ファイルごとに行う。結合後の仕様には選んだ宣言とその
依存を含め、依存先の名前は明示したファイルのスコープにだけ入る。
`rule #ID` と `grounding #id` はどちらも import と逆引きの対象にする。
大文字の既存ルール ID は、表記を `#` に変えても同じ ID として解決する。
モデルの宣言名と、仕様中のモデル・検査・実装への名前参照にも `#` を使える。
`spec-index` は参照先と参照元を記録し、同名のモデル内シンボルを `MODEL::NAME`
で区別する。式での `#` は集合の要素数を表す。
境界コンテキストに用語・ルール・実装リンクを入れ子で書ける。ルールの所有コンテキストと
検査対象は別で、内部モデルは `claim`、公開側の構成モデルはルートの一つの
`facade` を参照する `integration` で検査する。結合検査では異なる境界の読み書きポートで
つながる状態と、期待判定を確認する。送受信の単体検査を通したまま受信ガードを外す
対照で、境界間の不整合が反例として現れることを検証した。

### 検討中の書き方

モデルに固有の業務文と検査式を同じ場所に書く構文は未確定。
検討案と検証条件は [業務ルールと検査式を並べる案](../../docs/language-architecture.md#業務ルールと検査式を並べる案) に置く。
