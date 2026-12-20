# ドメイン仕様と検証

用語、境界コンテキスト、自然言語の規則、実装とテストへの参照は `.ideal` の `specification` に置きます。状態、操作、初期条件、検査式はモデルに書きます。短文投稿サービスを例に、参照の解決から結合検査までたどります。 [microblog の仕様](../examples/model-patterns/worker-microblog/model.spec.ideal)

## 用語と境界を宣言する

`model.project.ideal` の `specification` にルートの仕様ファイルを指定します。仕様の先頭にある `model` は、そのファイルに書いた `claim` と `grounding` の既定の参照先です。仕様に書くモデルや実装のパスはリポジトリのルートからの相対パスです。

`domain` の中に `context` を置き、`models` で構成モデルの名前空間を割り当てます。コンテキストの中には `term`、`rule`、`grounding` を書けます。モデル側の `belongs_to` は期待する所属を、`term #id for NAME` は用語とモデル宣言の対応を表します。仕様側で所属を移動または削除すると、モデル側の宣言行に診断が出ます。 [境界の定義](../examples/model-patterns/worker-microblog/delivery.spec.ideal) · [所属を宣言するモデル](../examples/model-patterns/worker-microblog/consumer.ideal)

プロジェクトで直接境界を指定する場合は `domains[].contexts` に割り当てます。`domains[].models` は同名の境界コンテキスト一つとして読まれます。

## 名前で取り込む

宣言や仕様からの参照は `#` 付きで書けます。たとえば `var #inFlight: set Delivery`、
`term #delivery for #inFlight`、`claim #AckAfterWrite holds` のように、モデルと仕様で
同じ名前を使います。コンテキストの `models = [#consumer]` や、実装への
`symbol: #queue` にも使えます。式で `#inFlight` と書くと集合の要素数になります。

各ファイルに `specification` を一つ置き、先頭の `import` で使う名前を指定します。import のパスは、その import を書いたファイルからの相対パスです。

```ideal
import { context #delivery-confirmation, term #delivery, term #timeline } from "./delivery.ideal"
```

参照できるのはそのファイルの宣言と、明示的に取り込んだ名前です。結合結果には選んだ宣言と必要な依存先が含まれます。依存先の名前を別のファイルから直接使う場合は、そのファイルでも import します。同じ ID が複数の種別にあるときは、`term #delivery` や `domain #delivery` のように種別を指定します。重複、未解決の名前、import の循環はエラーです。

## 自然言語の規則を検査に結ぶ

`rule #id` の `terms` に用語 ID を、`claim` に検査名と期待判定を書きます。対象モデルを変える場合は、検査名の前にモデルのパスを書きます。節ごとに対応を見直す規則では `clause #id` を使います。検査式との対応を確認した版は `reviewed` に記録できます。 [節レビュー](../crates/idealis-spec/README.md#clause-reviews)

規則をモデルの性質の隣に書くこともできます。モデルの中の `rule #id { … }` に `context`・`text`・`terms` と、`invariant`・`reachable`・`transition`・時相の性質を直接書きます。中の性質は、そのモデルを対象にした `claim` として扱われ、期待判定は性質の `expect`（省略時は種類ごとの既定）です。仕様が `model`・`facade`・`claim` で参照する `.ideal`・`.model` のモデルから読み込むので、`spec-check`・`traceability`・`spec-index` は仕様に書いた `claim` と同じ判定・反例・参照を返します。同じ規則 ID を仕様とモデルの両方に書くと重複エラーです。`.project.ideal` の断片に書いた規則は読みません。 [検査の試験](../crates/idealis-check/tests/model_rules.rs)

```ideal
rule #microblog.ack-after-write {
  context = #consumer
  text = { en: "Every acknowledged post has been applied.", ja: "ACK 済みの投稿は反映済みである。" }
  terms = [#ack, #applied]

  invariant #AckAfterWrite { acked in applied }
  reachable #AllAcked { acked = Post }
}
```

境界をまたぐ性質は、ルートの `facade` が指す構成モデルを `integration` で検査します。公開操作は部品の `export behavior` で示します。結合検査には、異なる境界の読み取りポートと書き込みポートが参照する共有状態が必要です。microblog では、再配信で行が増えないことを `holds`、再配信後に ACK できることを `reachable` で確認しています。 [公開側の規則](../examples/model-patterns/worker-microblog/public.spec.ideal) · [構成プロジェクト](../examples/model-patterns/worker-microblog/model.project.ideal)

`grounding #id` の `implementation` と `test` は、それぞれのファイルとシンボルを指します。Studio で参照をたどり、実装の振る舞いはリンクしたテストで照合します。 [microblog の実装照合](../examples/model-patterns/worker-microblog/README.md)

## 規則の範囲を例で確かめる

`law` は、claim を持つ規則に「出典」「前提」「扱わない範囲」と、claim が拒否すべき例・受理すべき例を持たせます。文と式が同じ範囲を述べているかは、式を読むより、具体的な状態が規則に反するかを判定するほうが確かめやすいからです。 [microblog の law](../examples/model-patterns/worker-microblog/model.spec.ideal)

```ideal
law #MICROBLOG-ACK-AFTER-WRITE {
  context = #delivery-confirmation
  text = { ja: "タイムラインへの反映処理を済ませてから配信を ACK する。" }
  authority = { ja: "README の「ACK の呼び出し」" }
  limits = { ja: "Queue の可視性タイムアウト切れによる二重配送は扱わない。" }
  terms = [#delivery, #timeline]
  claim #AckAfterWrite holds
  rejects "反映前の ACK" { state { acked = Earlier, applied = none } }
  admits "反映後の ACK" { state { acked = Earlier, applied = Earlier } }
}
```

- `text`、`authority`、`limits`、`terms` と、`claim` 1件が必須です。`assumes` は任意です。
- 例の本体は claim の種類で決まります。invariant は `state { ... }`、`transition ... on B` は `step B(arg = Atom) { before { ... } after { ... } }` です。reachable と時相性質の例は `unsupported` になります。
- 値は `none`、原子、`->`、`+` で書きます。指定するのは、claim の式が読む関係だけです。読まない関係を書くと警告、読む関係が欠けると `invalid` になります。

例はモデルの遷移を通さず、claim の式だけで判定します。guard で到達できない状態も例に書けます。

| 結果          | 意味                                                                              |
| ------------- | --------------------------------------------------------------------------------- |
| `matched`     | `rejects` で式が偽、`admits` で式が真                                             |
| `mismatch`    | その逆。`rejects` を他の性質だけが拒否した場合は `wrong-law` と表示する           |
| `invalid`     | 型・scope・多重度の違反、未知の原子、読む関係の欠落、操作や引数が `on` と合わない |
| `unsupported` | 例を評価できない性質の種類                                                        |

`rejects` が1件もない law は `uncalibrated` です。既定では警告で、`--require-calibration` を付けたときだけ未確定にします。

`law-check` は、例の判定に加えて、claim を検査した条件（checker、scope、整数の範囲、steps、fairness、判定）を `derivedLimits` として law の `limits` の隣に返します。人が書いた範囲と、検査で実際に確かめた範囲を並べて読むためです。例の評価の費用は 0146 で測り、7件の law の合計が 0.2 ms 程度でした。`law-check` の時間のほとんどは claim のモデル検査です。 [設計の調査](law-research.md)

## 説明と翻訳を書く

短い表記は `name = { en: "Delivery", ja: "配信" }` のように書きます。連続する `#|` 行は改行を保持した一つの文字列になります。空行は `#|` だけで表せます。モデルやコンポーネントに説明を付ける場合は、ソース断片ごとに `description` を一つ置きます。

```ideal
description = {
  en:
    #|Apply the post to the timeline.
    #|Acknowledge after the write completes.
  ja:
    #|タイムラインへ反映する。
    #|反映が終わったら ACK する。
}
```

日英の翻訳を必須にするには、プロジェクトの manifest に設定を加えます。

```json
{
  "localization": {
    "required": ["en", "ja"],
    "fallback": ["en", "ja"]
  }
}
```

翻訳を任意にする場合は `required` を空配列にします。タグなしの文字列は共有表記になり、必須の訳は言語タグで指定します。Studio は選択言語、共有表記、`fallback` の順に表示し、別言語に切り替わった場合は選択言語の訳がないことを表示します。フォールバックの既定は `en`、`ja` の順です。空の `fallback` では選択言語と共有表記を使います。`"pt-BR"` のような言語タグも指定でき、大文字と小文字は区別されません。

URL 部分を除いて1行が140文字を超えると、Studio と `text-lint` が折り返しを促します。

## CLI と Studio で確認する

リポジトリのルートで実行します。

```sh
just studio-build
checker=crates/idealis-check/target/debug/idealis-check
example=examples/model-patterns/worker-microblog

"$checker" spec-compile "$example/spec.ideal"
"$checker" spec-index "$example/spec.ideal" '#microblog.ack-replay'
"$checker" spec-index "$example/spec.ideal" '#AckAfterWrite'
"$checker" traceability "$example/spec.ideal" --rule '#MICROBLOG-ACK-AFTER-WRITE'
"$checker" spec-check "$example/spec.ideal" --require-integration
"$checker" law-check "$example/spec.ideal" --law '#MICROBLOG-ACK-AFTER-WRITE'
"$checker" text-lint "$example/spec.ideal" "$example/public.ideal"
```

- `spec-compile` は分割した仕様を結合し、JSON で表示します。
- `spec-index` は定義と参照のファイル・行を返します。`outgoing` はそのシンボルが参照する先、`incoming` はそのシンボルを参照する元です。同じモデル内の名前は `MODEL::NAME` でも検索できます。
- `traceability` は一つの規則から検査結果を引きます。検査から逆引きするには `--check MODEL CHECK` を使います。
- `spec-check` は規則全体を検査します。`--require-integration` は結合検査がない場合にエラーを返します。
- `law-check` は law の例の判定と claim の検査条件を返します。`--law` で1件に絞れます。

`just studio` で同じ仕様を開くと、**設計**から境界、用語、モデル、検査、実装・テストへ移動できます。ソースを保存すると、**差分プレビュー**で変更箇所を確認できます。 [Studio の操作](../tools/idealis-studio/README.md)
