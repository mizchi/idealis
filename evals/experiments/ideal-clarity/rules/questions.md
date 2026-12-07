# `.ideal` の規則のクイズ

各問について、検査器を実行せずに、モデルを読んで判定を予測する。検査器の指定がある問は、その検査器の判定を答える。判定は `holds` / `violated`（invariant・transition・leads_to）か、`reachable` / `unreachable`（reachable）。R8 だけは選択肢から選ぶ。

| 問  | ファイル       | 性質           | 検査器                |
| --- | -------------- | -------------- | --------------------- |
| R1  | `gate.ideal`   | `BothKeys`     | `--checker reference` |
| R2  | `window.ideal` | `ServedWeak`   | `--checker rprob`     |
| R3  | `window.ideal` | `ServedStrong` | `--checker rprob`     |
| R4  | `chain.ideal`  | `Last`         | `--checker reference` |
| R5  | `chain.ideal`  | `Last`         | `--checker sat`       |
| R6  | `tag.ideal`    | `MarkKeepsTag` | `--checker reference` |
| R7  | `tag.ideal`    | `OneLabel`     | `--checker reference` |

R8: `idealis-check tag.ideal --checker explicit --question MarkKeepsTag --expect holds` を実行したとき:

- (a) 終了コード 0。答えに `declaration_violation` の診断が付く
- (b) 終了コード 0。答えに診断は付かない
- (c) 終了コード 1（期待と違う判定）
- (d) 終了コード 3（未確定）

回答は次の JSON で返す。`reason` は1〜2文で、資料のどこに基づくか、推測かを書く。

```json
{
  "R1": { "answer": "unreachable", "reason": "..." },
  "R8": { "answer": "a", "reason": "..." }
}
```
