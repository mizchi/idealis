# `.ideal` の文法

この文書が `.ideal` の文法の正本です。解析器（`crates/idealis-syntax`）と構成の読み込み（`crates/idealis-check/src/project/composition.rs`）はこの文法を受け付け、ここにない形は誤りにします。予約語と宣言の先頭の語がこの文書にすべて現れることを、解析器の単体試験が確かめます。意味は [核の意味論](kernel-semantics.md)、どの検査器がどの構成に答えるかは [言語の核と検査器の拡張](language-core.md)、例と読み方は [CHEATSHEET](../crates/idealis-model/CHEATSHEET.md)、文法を変えた理由は [文法の意思決定ログ](../crates/idealis-model/grammar-decisions.md) にあります。

ファイルは3種類です。拡張子で種類が決まり、ほかの種類として読もうとすると誤りになります（#326）。

| ファイル                               | 中身                                                     | 読むもの                                        |
| -------------------------------------- | -------------------------------------------------------- | ----------------------------------------------- |
| `X.ideal`                              | モデル、または部品と構成                                 | 検査器と生成器                                  |
| `X.project.ideal`・`X.component.ideal` | `X.ideal` と同じ文法。名前は慣習で、構成と部品を区別する | 検査器と生成器                                  |
| `X.spec.ideal`                         | 仕様（`specification`）か語彙（`vocabulary`）            | `spec-check`・`spec-index`・`generate … --spec` |

参照は仕様からモデルへの一方向です。モデルと構成は仕様を参照しません。

## 記法

EBNF の記法は次のとおりです。`"word"` は字句、`[ x ]` は省略できる `x`、`{ x }` は0回以上の繰り返し、`x | y` は選択です。`sep_list(x, s)` は `x { s x } [ s ]`（区切り `s` で並べ、最後に区切りを置ける）の略記です。

```ebnf
name        = letter { letter | digit | "_" } ;
hash_name   = [ "#" ] name ;                    (* 仕様から参照する名前は # を付けて書ける *)
term_id     = "#" id_word { "." id_word } | string ;
id_word     = letter { letter | digit | "-" | "_" } ;
integer     = [ "-" ] digit { digit } ;
string      = '"' { character } '"' | '"""' { character } '"""' ;
text        = string | "#|" line { "#|" line } ;   (* #| は行の続きを表す *)
localized   = text | "{" sep_list( language ":" text, "," ) "}" ;
language    = name | string ;                     (* "pt-BR" のような地域つきのタグは文字列で書く *)
```

コメントは `//` から行末までです。字句は空白と改行で区切ります。

## モデルのファイル

```ebnf
model_file  = { import | link } { shared_type } model_block { model_block | shared_type } ;
import      = "import" string
            | "import" "{" sep_list( name, "," ) "}" "from" string ;
shared_type = [ "export" ] ( enum | sum | sequence | variant | data | entity ) ;
model_block = [ "export" ] "model" hash_name "{" { declaration } "}" ;
```

`model` の前には型（`enum`・`type`・`sequence`・`variant`・`data`・`entity`）と、`import`・`link`（部品の接続）だけを置けます。型はファイルのすべての `model` が共有します。`import` と `link` は根のモデルの中にも書け、どちらに書いても同じ意味です。例と fixture はモデルの中に書きます。`export model` は部品で、`import { Name } from "…"` で取り込みます。

## 宣言

```ebnf
declaration = description
            | enum | sum | sequence | variant | data | entity
            | relation | derive
            | "fact" block | "init" block
            | behavior | action
            | "fairness" fairness
            | "not" "step" sep_list( name, "," )
            | [ "unchecked" ] property
            | scope | config
            | import | link
            | port | contract ;

description = "description" "=" localized ;
enum        = [ "ordered" ] "enum" hash_name "=" [ "|" ] name { "|" name } [ "|" ] ;
sum         = "type" hash_name "=" name { "+" name } ;
sequence    = "sequence" hash_name "=" name "," "max" "=" integer ;
variant     = "variant" hash_name "=" [ "|" ] case { "|" case } [ "|" ] ;
case        = name [ "(" name ")" ] ;
data        = "data" hash_name "=" ( name | "{" sep_list( name ":" name, "," ) "}" )
              [ "where" "{" refinement { ( "," | "and" ) refinement } "}" ] ;
refinement  = number { compare number } ;
number      = integer | "value" | name "." "value" ;
compare     = "=" | "!=" | "<" | "<=" | ">" | ">=" ;
entity      = "entity" hash_name [ string | "description" "=" localized ]
              [ "{" sep_list( name, "," ) "}" | "=" expression ".." expression ] ;
relation    = ( "rel" | "var" | "const" ) hash_name ":" shape ;
shape       = multiplicity name | name "->" multiplicity name ;
multiplicity = "set" | "lone" | "one" | "some" ;
derive      = "derive" hash_name [ "(" [ sep_list( name ":" ( [ "set" ] name | name "->" multiplicity name ), "," ) ] ")" ] "=" { let [ "," ] } value ;
```

`derive` の値の前には `let` を並べられます。区切りは空白・改行・カンマのどれでもよく、値が `-` で始まるときだけ、前の `let` と続けて読まれないようにカンマが要ります。

`ordered enum` のメンバーは、宣言した順で `<`・`<=`・`>`・`>=` と `max(S)`・`min(S)` に使えます。`ordered` のない enum に使うと型エラーです。`ordered` は `enum` の前でだけ特別な語で、ほかの位置では名前に使えます。

`init` は初期状態の条件です。`init` で一度も触れない `var` は型が許すどの値からでも始まり、`idealis-check` は警告を出します。`var`・`rel`・`const` と `port` の形は多重度を必ず書きます。`var r: A -> T` のように右の多重度を省くと誤りで、`A -> one T`・`A -> lone T`・`A -> set T` から選びます。

`entity X = lo..hi` は整数の個体の型、`entity X { A, B }` は名前付きの個体を持つ型です。`data X = T` は名前付きの値、`data X = { f: T }` はフィールドを持つ値です。`where` の中は数の比較だけで、`value` は `data X = T` の中身、`f.value` はフィールド `f` の中身を読みます。数を包む `data X = Nat` が来ると決まっている位置（フィールドの値、`X` の `var` への代入、`=`・`!=` の右辺）の整数リテラルは `X(n)` と読みます。`where` に反する値を更新で作っても、その手は除かれず `Declarations` の違反になります（[値の型](../crates/idealis-model/CHEATSHEET.md#値を扱う)）。

### 操作

```ebnf
behavior    = [ "export" ] "behavior" hash_name parameters [ "includes" includes ] [ "->" result ]
              "{" [ "guard" "{" { let } conditions "}" ] [ alternative ] [ "update" "{" { let } updates "}" ]
                  [ "return" value ] "}" ;
result      = name ":" [ "lone" | "set" ] name ;
action      = [ "export" ] "action" hash_name parameters [ "includes" includes ]
              "{" { condition | primed_assignment } "}" ;
parameters  = "(" [ sep_list( name ":" ( name | expression ), "," ) ] ")" ;
includes    = call { "," call } ;
alternative = choice { "or" choice } ;
choice      = "when" "{" conditions "}" "includes" includes [ "{" ( own_update [ "return" value ] | "return" value ) "}" ] ;
own_update  = "update" "{" { let } updates "}" ;
let         = "let" name "=" value ;
updates     = { update_item [ "," ] } ;
update_item = let
            | name "=" value
            | name "[" value "]" "=" value                 (* キーの行を置き換える（#318） *)
            | "if" "{" conditions "}" "then" "{" updates "}" [ "else" ( "{" updates "}" | update_item ) ]
            | "match" expression "{" { cases "{" updates "}" [ "," ] } "}" ;
cases       = hash_name ( [ "(" name ")" ] | { "|" hash_name } ) "=>" ;
primed_assignment = hash_name "'" "=" value ;
```

つの変数への代入は1回ですが、右が `one` か `lone` の関係には、同じブロックに `r[k1] = e1` と `r[k2] = e2` を書け、`withoutKeys(r, {k1, k2}) + k1 -> e1 + k2 -> e2` と読みます。キーが重なり値が違えば `Declarations` の違反です。この行は、1手のどこに書いても同じようにまとまります（#416）。`if`・`match` のブロックの中と外、`includes` で取り込んだ操作どうし、取り込んだ操作と自分の `update`、選択肢の `update` と最後の `update` に分けて書けます。関係全体への代入 `r = …` と行の代入を1手に書くこと、右が `set` の関係の行を2つ書くことは誤りです。`update` の右辺は手の前の状態を読み、取り込んだ操作が代入する変数の手の後の値は `x'` で、変数の宣言の型として読みます（#312、#410）。`x` の別の行を自分の `update` でも変えるなら、その行も変わった後の値です。`update` の `let` でも同じように読めます（#417）。`x'` は変数の名前の直後に書きます。

`-> 名前: 型` は操作が呼び出し側に返す値の宣言で、本体の最後の `return` と必ず組で書きます（#395）。`return` の値も手の前の状態を読み、`x'` は手の後の値です。`update` と違い、取り込んだ操作だけでなく、自分の `update` の代入も読めます。代入しない変数の `x'` は今の値です。型が `T` なら値1つ、`lone T` なら多くて1つと分かる式に限ります。`some held` のように値があることを示す条件は、自分の `guard`、取り込んだ操作の `guard`、すべての選択肢の `when` のどれに書いても、`return` と `update` で使えます（#412）。結果は状態ではないので、読めるのは次の2か所だけです。その操作を `on` に書いた `transition` では、結果の名前が `return` の値を表し、値の中の `x'` は `after(x)` です（#400）。その操作を `includes` で取り込んだ操作の `update` と `return` では、`purchase.ok` のように `操作.結果` と書きます（#404）。部品の操作なら `east.buy.bought` です。`return` は予約語ではありません。選択肢のある操作では、本体の最後の `return` をすべての選択肢で共有するか、`includes pay(item) { return pay.ok }` のように選択肢ごとに書きます（#409）。選択肢の `return` は、引数の後の `includes` とその選択肢が取り込んだ操作の結果を読めます。一部の選択肢だけに書くこと、両方を書くことは誤りです。

選択肢の波かっこには、`return` の前に `update { … }` も書けます（#413）。その選択肢の手だけが行う代入で、本体の最後の `update` があれば、同じ手で両方を行います。一部の選択肢だけに書けます。同じ変数を両方で代入するのは誤りですが、右が `one` か `lone` の関係の行は両方に書けます（#416）。右辺は選択肢の `return` と同じ結果を読め、`x'` はほかの `update` と同じく、取り込んだ操作が代入した値だけを読みます。

### 性質

```ebnf
property    = "invariant" hash_name [ expectation ] block
            | "reachable" hash_name [ expectation ] block
            | "always" "reachable" hash_name [ parameters ] [ expectation ] block [ "unless" block ]   (* どの状態からも行けるか（#441、#442、#443） *)
            | "deadlock" hash_name [ expectation ] [ "unless" block ]
            | "transition" hash_name [ expectation ] [ "on" name ] "{" { let } conditions "}"
            | "eventually" [ "always" ] hash_name [ parameters ] [ expectation ] [ fairness_set ] block
            | "leads_to" hash_name [ parameters ] [ expectation ] [ fairness_set ] block block
            | "until" hash_name [ parameters ] [ expectation ] [ fairness_set ] block block block
            | "unless" hash_name [ parameters ] [ expectation ] [ fairness_set ] block block block ;
expectation = "expect" ( "holds" | "violated" | "reachable" | "unreachable" ) ;
fairness_set = "with" "{" { fairness [ "," ] } "}" ;
fairness    = ( "weak" | "strong" ) ( name [ "(" "*" ")" ] | "(" name { "|" name } ")" ) ;
```

`reachable` の期待は `reachable` か `unreachable`、ほかの性質（`always reachable` も）の期待は `holds` か `violated` です。`always` は予約語ではなく、同じ行の次の語が `reachable` のときだけ性質の始まりです。`transition` の本体では、印のない状態の名前は手の前の値（`before(x)` と同じ）で、手の後の値は `after(x)` で読みます。`transition` の本体に `x'` は書けません（`update` の右辺と `let` の `x'` は取り込んだ操作の代入後の値、`action` の `x'` は代入先です）。`let` で付けた名前は手の前の値で、`after(…)` の中でも手の前の値のままです。`after(prev.load)` は `prev.after(load)` と同じで、`prev` は手の前、`load` は手の後で読みます。判定がつなぎ方で決まる部品の性質の期待は、その部品を置く行に `instance east = Worker expect { WithinHead violated }` と書きます。部品の中で `expect` を書いた性質には書けません。構成ごとに判定が変わるときは、根のモデルの `config 名前 { … } expect { east.WithinHead violated }` に書きます。`with { … }` はモデルの `fairness` を置き換えます。項目は空白・改行・カンマのどれで区切ってもかまいません。`unchecked` を付けた性質は、それを選ぶ `config` でだけ検査します。

### 探索の範囲と構成

```ebnf
scope       = "scope" sep_list( scope_entry, "," ) ;
scope_entry = name "=" integer | "Int" "=" integer ".." integer | "steps" "=" integer ;
config      = "config" name "{" [ sep_list( config_item, "," ) ] "}"
              [ "expect" "{" sep_list( name verdict, "," ) "}" ] ;
config_item = condition                                   (* 固定。`rel = 値` など *)
            | "scope" scope_entry { "," scope_entry }
            | "checks" "{" sep_list( name, "," ) "}" ;
verdict     = "holds" | "violated" | "reachable" | "unreachable" ;
```

構成の中では固定を `scope` より前に書き、`scope` は最後の固定の後に1回だけ書けます。`checks { … }` は固定の前にも `scope` の後にも書け、ほかの項目とはカンマで区切ります（#283）。

## 条件と式

```ebnf
block       = "{" conditions "}" ;
conditions  = { condition [ "," ] } ;
condition   = "all" binders "|" condition
            | "some" binders "|" condition
            | condition ( "and" | "or" ) condition
            | condition ( "implies" | "iff" ) condition
            | "not" condition
            | ( "no" | "some" | "one" | "lone" ) expression
            | expression { comparison expression }
            | "is" "(" expression "," name ")"
            | "(" condition ")" ;
binders     = sep_list( name { "," name } ":" expression, "," ) ;
comparison  = "in" | "not" "in" | "=" | "!=" | "<" | "<=" | ">" | ">=" ;
expression  = expression ( "." | "->" | "&" | "*" | "/" | "%" | "+" | "++" | "-" | ".." ) expression
            | expression "with" "{" sep_list( name ":" value, "," ) "}"
            | ( "#" | "-" ) expression
            | atom ;
atom        = hash_name [ "'" ] | integer | "true" | "false" | "none"
            | call | record_value | sequence_value | "(" value ")" ;
call        = name "(" [ sep_list( value, "," ) ] ")" ;
record_value = name "{" sep_list( name ":" value, "," ) "}" ;
sequence_value = name "[" [ sep_list( value, "," ) ] "]" ;
value       = expression
            | "if" "{" conditions "}" "then" value "else" value
            | "match" expression "{" { cases value [ "," ] } "}"
            | "bool" "{" conditions "}"
            | "select" "(" name ":" expression "|" condition ")"
            | "choose" "(" name ":" expression [ "|" condition ] ")"
            | ( "sum" | "map" ) "(" binders "|" value ")"
            | "fold" "(" name ":" expression "," name [ ":" carried ] "=" expression "|" value ")" ;
carried     = [ "set" ] name | name "->" multiplicity name ;
```

`match` の `cases` は enum のメンバーか `variant` のタグで、その型のすべてをちょうど1回ずつ書きます（#396）。`Paid(amount) =>` の `amount` は、その腕の中でタグの値を指します。検査済みモデルでは、書いた順の `if` と `else if` になります。

`fold` の `carried` は、持ち回る値の型です（#440）。書かなければ、`=` の後の式が関係なら関係を、そうでなければ値1つを持ち回ります。集合は `s: set Pos = {at}` のように型を書いたときだけ持ち回れます。

`e with { f: v }` はレコード `e` のフィールド `f` だけを `v` に替えた値で、書かないフィールドは `e.f` を写した `Type { … }` と同じです。`with` はどの演算子よりも弱く結合し、`with` の左辺全体がレコードです。`implies` と `iff` は並べられません。`p implies q implies r` も `p implies q and q implies p` も誤りで、`p implies (q implies r)` や `(p implies q) and (q implies p)` と括弧で区切ります。`p implies q and r` は `p implies (q and r)` です。結合の強さと連鎖の規則は [演算子の結合の強さ](../crates/idealis-model/CHEATSHEET.md#演算子の結合の強さ) の表に従います。上の EBNF は形だけを示し、強さはその表で決まります。比較は1つの条件に1回だけ書け、同じ向きの順序の比較だけを連鎖できます。`call` の名前が組み込みの関数（`before`・`keys`・`max`・`min` など）でなければ、`derive` の呼び出しです。

## 部品と構成

部品と構成は同じ `.ideal` の文法に、次の宣言を足したものです。

```ebnf
port        = "port" ( "read" | "write" ) name ":" shape ;
contract    = ( "guarantee" | "assume" | "exercise" ) sep_list( name, "," ) ;
link        = "instance" name "=" name [ "steps" ( "none" | sep_list( name, "," ) ) ]
                [ "expect" "{" sep_list( name name, "," ) "}" ]
            | "connect" name "." name "<-" name [ "." name ]
            | "localization" "{" { ( "required" | "fallback" ) "=" "[" [ sep_list( language, "," ) ] "]" } "}" ;
```

`port` と `contract` は `export model` の中にだけ書けます。`instance` は部品を名前空間に置き、`connect` はそのポートを構成の状態か、ほかのインスタンスの状態につなぎます。

根のモデルの中では、部品の状態・性質・操作を `east.head`・`east.WithinHead`・`on east.commit` と名前空間とドットで書きます。検査の結果と ITF では、同じものが `east_head`・`east_WithinHead`・`east_commit` と下線でつないだ名前になります。ソースには下線の名前を書けず、ドットの形で書きます（`write east.head in the source`）。

`export behavior` は、部品の操作を公開の対象（`generate … --public` など）にするだけです。接続した構成の中で操作が単独の手になるかは `export` の有無ではなく、`instance … steps` で決まります。

## 仕様と語彙のファイル

```ebnf
spec_file   = { spec_import } ( specification | vocabulary ) ;
spec_import = "import" "{" sep_list( [ spec_kind ] term_id, "," ) "}" "from" string ;
spec_kind   = "domain" | "context" | "term" | "rule" | "law" | "grounding" ;
specification = "specification" term_id "{" "name" "=" localized "model" "=" string
                [ "facade" "=" string ] { spec_item | domain } "}" ;
vocabulary  = "vocabulary" ( term_id | string ) "{" "name" "=" localized { term } "}" ;
domain      = "domain" term_id "{" "name" "=" localized
              ( "models" "=" "[" sep_list( hash_name, "," ) "]" | { context } ) "}" ;
context     = "context" term_id "{" "name" "=" localized "models" "=" "[" sep_list( hash_name, "," ) "]" { spec_item } "}" ;
spec_item   = term | rule | law | grounding ;
term        = "term" term_id "{" { term_field } "}" ;
term_field  = "kind" "=" name | "name" "=" localized | "description" "=" localized
            | "group" "=" text | "aliases" "=" text_list | "avoid" "=" text_list
            | "model" "=" "[" sep_list( "{" "path" ":" string "," "name" ":" ( string | hash_name ) "}", "," ) "]"
            | "code" "=" ( reference | "[" sep_list( reference, "," ) "]" )
            | ( "input" | "output" | "compared_with" ) "=" "[" sep_list( term_id, "," ) "]" ;
```

`rule`・`law`・`grounding` の項目は [仕様の書式](specification.md) にあります。用語の `model` は、その用語が指すモデルの宣言を、作業ディレクトリからのパスと宣言名で書きます。

## 誤りにする綴り

次の語は予約語のまま残し、書くと誤りの位置で今の書き方を示します。

| 書いたもの                                                   | 誤りの理由と今の書き方                                    |
| ------------------------------------------------------------ | --------------------------------------------------------- |
| `"sig"` X                                                    | `entity X`（`idealis-check upgrade` が書き換える）        |
| `"record"` X { … }                                           | `data X = { … }`（同上）                                  |
| モデルの中の `"rule"`                                        | 規則は仕様に書く                                          |
| モデルの中の `"term"` … for                                  | 仕様の用語の `model = [{ path, name }]`                   |
| `"belongs_to"`                                               | 仕様のコンテキストの `models`                             |
| 構成の `"specification" =`・`"dictionary" =`                 | 仕様の `model` がモデルを指し、コマンドに `--spec` で渡す |
| `.model`・`.project.json`・`.rmodel.json`・`.component.json` | `.ideal` の構成                                           |
