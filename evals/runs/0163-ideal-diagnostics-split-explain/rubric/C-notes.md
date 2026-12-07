# 判定者 C（DDD で要件を書く設計者・検証の初心者）のメモ

## 全体

28 件中 22 件は what / where / why / how の4項目すべてで、出力だけを読めば直せた。専用の診断コード（`trailing-separator`、`update-separator`、`let-order`、`quantifier-binders`、`arrow-precedence`、`tag-parentheses`、`join-sorts`、`lone-integer`、`payload-single-value`、名前の typo）は規則・修正行・位置がそろっていて、初心者でも迷わない。runtime error の `scope-exit` と `domain` も、具体的な経路（path）と値の変化（was / became）があるので「どの操作でどう壊れたか」がドメインの言葉で追える。これは設計者にとって一番ありがたい形式。

## 人間にとって難しかった種類

1. **汎用の構文エラー（unexpected-token）**
   h-p4（if に else が無い）、h-p5（`is(state, Packed())`）が最悪だった。why は「直前のブロック（guard / update）の一般規則」を貼るだけで、実際に破った規則（if には else が要る、`is` にはタグ名だけを書く）とずれている。fix も「上の規則に従って書き直せ」で、何も言っていないのと同じ。h-p4 は位置も1行ずれて閉じ括弧を指すため、update の書き方が悪いと読み違える。h-p1 / h-p2 は why にたまたま正しい演算子や例が含まれていて助かったが、それは偶然の産物。
   メッセージ文の `where else was expected` / `where ) was expected` はキーワードがバッククォートで囲まれておらず、英語として「他のどこか」と読めてしまう。

2. **multiplicity のテンプレート化した fix**
   `one` / `lone` の違反では fix 文が固定で、「キーに値が無いことを要求」「ちょうど1要素」「`++` を使え」を全部並べる。h-r3 は既に `++` を使っていて、本当の原因は `b -> Member`（`m` の書き間違い）なのに、why も fix も `+` と `++` の話をするので完全に誤誘導される。h-r2 は単一値の var に `++` やキーの話は当てはまらない。value 行の `{B1 -> M1, B1 -> M2}` を見て「Member 全体を入れた」と気づけるのは、ある程度慣れた人だけ。

3. **集合の型の不一致（set-sorts）**
   `Set[Voter] and Set[Nat]` は「集合に数を足した」ことの表現としては正しいが、位置が behavior の先頭（列1）を指すので、どの式か探す必要がある。そして、数を数えるには `#` を使うという、初心者が本当に知りたい情報が出ない。h-t2 も「同じ型にせよ」だけで、意図した性質をどう書くかには届かない。

## 出力の形式で困った点

- `--> 行:列` の位置が、runtime error と一部の type error では behavior / 宣言の先頭（列1）になる。複数行の update では、どの代入が原因か自分で探す必要がある。
- `checker message:` の行は内部の文言（`expected a name, got "var"`、`declaration_violation`、`expected =, got "next"`）で、本文と食い違うことがある。初心者はどちらを信じればよいか迷うので、人間向けには不要か、補足と分かる見せ方にしてほしい。
- why に `Declarations` や `sorts` のような検査器内部の用語が出ると、DDD の語彙では意味が取れない。
- fix が具体的な修正行を示すケースと、「上の規則に従え」で終わるケースの差が大きい。後者は事実上 how が無いのと同じなので、出せないならそう明示した方が誤解が少ない。
