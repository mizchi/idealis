# はじめての Idealis

図書館では1冊を同時に借りられるのは1人です。返却すると借り手はいなくなりますが、貸し出したことのある本として記録は残ります。

Idealis では、こうした業務の用語と操作を `.ideal` ファイルに書き、どんな操作順でも規則が守られるかを検査できます。

## 貸出モデルを書く

次の内容を `library.ideal` として保存します。

```ideal
model Library {
  entity Copy "図書館が所蔵する1冊"
  enum Member = Aki | Ren

  var borrower: Copy -> lone Member
  var everBorrowed: set Copy
  init { no borrower, no everBorrowed }

  behavior borrow(c: Copy, m: Member) {
    guard { no c.borrower }
    update {
      borrower = borrower + (c -> m)
      everBorrowed = everBorrowed + c
    }
  }

  behavior giveBack(c: Copy, m: Member) {
    guard { m in c.borrower }
    update { borrower = borrower - (c -> m) }
  }

  invariant LoanIsRecorded { keys(borrower) in everBorrowed }
  reachable RenCanBorrow { some c: Copy | Ren in c.borrower }
  transition ReturnKeepsRecord on giveBack { unchanged(everBorrowed) }

  scope Copy = 1
}
```

`entity Copy` で「蔵書の1冊」に名前を付けます。引用符内の説明は、後で生成する用語集にも使われます。`scope Copy = 1` で検査対象を1冊に絞り、`enum Member` には名前付きの会員を2人置きます。

`borrower` は蔵書と会員の対応です。`lone` は蔵書1冊につき会員が0人か1人という制約で、`c.borrower` でその本の借り手を読めます。`everBorrowed` は貸し出したことのある本の集合です。どちらも `var` で宣言し、`init` で空から始めます。

`borrow` の `guard` は、その本に借り手がいないときに成立します。`update` は貸出の組 `c -> m` と履歴を加えます。

右辺はすべて操作前の状態を読み、更新は同時に反映されます。`giveBack` が更新するのは `borrower` だけなので、`everBorrowed` はその値を保ちます。

関係への `+` は和集合で、借り手を置き換えずに加えます。`guard` を外して貸出中の本をもう一度貸すと、1冊に借り手が2人になり、`lone` に反します。この更新の後は探索されず、組み込みの問い `Declarations` が `violated` を返します。ほかの問いの `holds` と `unreachable` は、探索が完全でなくなるので `unknown`（診断 `declaration_violation`）になります。演算子の結合の強さ、条件の区切り、判定の語、公平性の規則は[チートシートの読み方の規則](../crates/idealis-model/CHEATSHEET.md#読み方の規則)にまとめています。

| 検査したいこと                                       | このモデルでの書き方                                                                                                |
| ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| 到達するすべての状態で、貸出中の本が履歴に載っている | `invariant LoanIsRecorded`。 `keys(borrower)` は貸出中の本の集合で、`in` は集合の包含を表します。                   |
| Ren が借りている状態に一度でもたどり着く             | `reachable RenCanBorrow`。 `some c: Copy \| ...` で、条件に当てはまる本が存在するかを調べます。                     |
| 返却しても履歴が変わらない                           | `transition ReturnKeepsRecord on giveBack`。 `unchanged(e)` は1回の操作の前後で `before(e) = after(e)` を求めます。 |

履歴は貸出のたびに増え得ます。返却の前後に限って値を比較したいので、`ReturnKeepsRecord` には `transition ... on giveBack` を使います。

## 検査して、反例を読む

リポジトリのルートに `library.ideal` を保存した場合は、次のコマンドで実行できます。

```sh
cargo build --locked --manifest-path crates/idealis-check/Cargo.toml
checker=crates/idealis-check/target/debug/idealis-check

"$checker" library.ideal --checker reference --question LoanIsRecorded --expect holds
"$checker" library.ideal --checker reference --question ReturnKeepsRecord --expect holds
"$checker" witness library.ideal RenCanBorrow
```

最初の2件は `holds` です。3件目は `reachable` を返し、`trace.commands` に Ren が蔵書 `Copy0` を借りる操作が1件入ります。

```json
[{ "c": "Copy0", "kind": "borrow", "m": "Ren" }]
```

貸出の `update` から `everBorrowed = everBorrowed + c` を外して、次のコマンドを実行します。

```sh
"$checker" witness library.ideal LoanIsRecorded
```

`violated` が返ります。最初の貸出で `borrower` に組が入り、履歴は空のままです。違反までの操作は `trace.commands`、違反時の状態は `trace.finalState` にあります。

確認したら更新を戻します。ここで確かめたのは、蔵書1冊と会員2人のモデルでの振る舞いです。SAT のトレース長はコマンドで指定します。

```sh
"$checker" library.ideal --checker sat --question RenCanBorrow --sat-steps 1 --expect reachable
```

`--sat-steps` は初期状態からの遷移（操作）の数で、どの検査器の `steps` とも同じ数え方です。1なら初期状態と貸出1回の後の状態を調べます。上限内で見つからなければ `unreachable`（`bounded`）が返り、上限内での未発見を表します。[検査の合格条件](language-architecture.md#一つのモデルから検査を組み合わせる)

`--max-states` などで制限する探索予算は別にあり、予算切れなどで結果が未確定なら `unknown` が返ります。使える検査器は `"$checker" capabilities library.ideal` で確認できます。

## 「貸出中なら、いずれ返却される」を書く

元のモデルの `scope` の前に次の性質を追加します。

```ideal
leads_to LoanEventuallyReturns(c: Copy) with { weak giveBack(*) }
  { some c.borrower }
  { no c.borrower }
```

`leads_to` は1冊ごとに、貸出中になった時点からいずれ借り手がいない状態に戻ることを求めます。引数のない性質は `leads_to Returned with { weak giveBack(*) } { some borrower } { no borrower }` のように、名前の後の `(c: Copy)` を省いて書きます。`weak giveBack(*)` は、実行可能なままに留まる引数の組について、返却がいずれ実行されるという仮定です。

```sh
"$checker" library.ideal --checker rprob --question LoanEventuallyReturns --expect holds
```

この仮定の下では `holds` です。`with { weak giveBack(*) }` を `with {}` にして、次のコマンドを実行すると、貸し出した後に返却せず留まり続ける反例が見つかります。確認したら `with { weak giveBack(*) }` に戻します。

```sh
"$checker" witness library.ideal LoanEventuallyReturns --checker rprob
```

## 用語と型を実装へ持っていく

ソースに書いた `Copy` の説明は用語集に、`Member` や操作の引数は実装用の型に出せます。TypeScript では会員の型が `"Aki" | "Ren"` になります。Rust や Go にも同じソースから型を生成できます。

```sh
"$checker" generate library.ideal glossary
"$checker" generate library.ideal typescript
"$checker" generate library.ideal rust
"$checker" generate library.ideal go
```

金額に名前を付けるなら `record Amount { units: Nat }`、決済状態ごとに持つ値が違うなら `variant Payment = Pending | Captured(Receipt)` と書けます。`scope Int = 0..2` と指定すると、このモデルで扱う自然数は0、1、2です。

注文と決済の例では、型とプロパティベーステストの境界ケースを生成します。操作前は `validate` で入力を検査し、操作後は実装の状態をモデルと照合します。途中の観測は ITF というトレース形式で保存して再生できます。[注文と決済の実行例](../examples/model-patterns/checkout/README.md)

自然言語の規則は `.ideal` の `specification` に書き、`claim` にモデルの性質名と期待判定を指定します。[仕様の書き方](specification.md)

### 説明を複数行・複数言語で書く

最初のモデルの `entity Copy "図書館が所蔵する1冊"` を次の宣言に置き換えられます。`//` で始めた行はソースを読む人へのコメントで、`description` の本文は用語集に残ります。

```ideal
// 貸出と返却は、所蔵する1冊を単位に扱う。
entity Copy description = {
  default: "図書館が所蔵する1冊",
  en: """A single copy held by the library.
Copies with the same title are tracked separately.""",
  ja: """図書館が所蔵する1冊。
同じ題名でも、所蔵する1冊ずつを区別します。"""
}
```

`"""` の間は改行や空白も本文に入ります。言語指定が不要なら `entity Copy description = """…"""` と書けます。`"en-US"` のようにハイフンを含む言語タグは引用符で囲み、出力では `en-us` になります。

```sh
"$checker" generate library.ideal glossary-localized
```

`glossary-localized` は全言語を出力します。`glossary` は従来どおり、言語指定のない説明と `default` を平坦な JSON に出します。

### ほかのモデルを読む

会員管理を貸出の外に出すと、資格を直接読む場合と通知で受け取る場合で、停止直後の振る舞いが変わります。[貸出と会員管理をつなぐ例](../examples/model-patterns/library-membership/README.md)

待ち行列の `sequence`、固定の関係 `rel` とその制約 `fact`、複数ファイルの接続はチートシートに例があります。[文法チートシート](../crates/idealis-model/CHEATSHEET.md)

画面遷移や Node.js のタスク実行順序にも、同じ構文で状態と操作を書けます。[環境別のモデルパターン](model-patterns.md)
