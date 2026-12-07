# law の調査メモ

調査日: 2026-12-06。`specification` の `law`（[0145](../evals/iterations/0145-law-examples.md)、[0146](../evals/iterations/0146-law-example-cost.md)）を設計するときに参照した実例と文献をまとめる。下の「対応」は設計時の判断で、文献がこの組み合わせを提案しているという意味ではない。全フィールドを一つの規則レコードにまとめた先行例は見つからなかったが、網羅的に調べたわけではないので、新規性の主張には使わない。

## 実例

- [TanStack Oracles](https://tanstack.com/blog/introducing-tanstack-oracles): 規則を `OracleLaw { statement, authority, limits }` として持ち、3つとも必須にしている。calibration では、壊した履歴を正しい law が拒否するかを確かめる。どの law が拒否したかの帰属まで見るので、wrong-law の判定はここから取った。
- [bend](https://github.com/bendlang/bend): `LAWS.bend`（人が書く主張）と `PROOF.bend`（AI が書く証明）を分けている。issue #1904 では、law の意味を決める helper を AI が書き換えたため、law が意図より弱くなった。#1318 では、説明文が law の主張より強いことを述べていた。

## law の各部分と文献

| idealis の部分              | 主な出典                                                                     | 関連                                                                                                  |
| --------------------------- | ---------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| `text`                      | TanStack `statement`                                                         | FRET の構造化自然言語（Giannakopoulou ら, REFSQ 2020）、Specification Patterns（Dwyer ら, ICSE 1999） |
| `authority`                 | TanStack `authority`                                                         | ADR（Nygard, 2011）、IBIS（Kunz と Rittel, 1970）                                                     |
| `assumes` / `limits`        | Zave と Jackson, "Four Dark Corners of Requirements Engineering", TOSEM 1997 | TanStack `limits`。世界についての仮定と、機械に対する要求を分ける                                     |
| 導出する limits             | —                                                                            | Dwyer らの scope 語彙。checker・scope・fairness・`complete` / `bounded` は idealis の判定の区別による |
| `rejects` / `admits`        | AUnit（Sullivan, Wang, Khurshid, ICST 2018）                                 | Endres ら（FSE 2024）、Lahiri（FMCAD 2024）: 自然文から作った仕様の正しさと判別力を例で測る           |
| wrong-law と `uncalibrated` | TanStack `Calibration.law`                                                   | Jahangirova, Clark, Harman, Tonella（ISSTA 2016）: oracle の偽陽性・偽陰性を測って改善する            |
| 式の変異（0145 の計測）     | MuAlloy（ICSE 2018）                                                         | Chockler, Kupferman, Vardi（TACAS 2001）の coverage                                                   |

## 範囲外にしたものと文献

0145・0146 で扱っていない。採用するには別の計画が要る。

- 非空虚性（`witness`）: Beer ら（FMSD 2001）の interesting witness、Kupferman と Vardi（CHARME 1999）。
- law 単位の `reviewed` と `stale`: bend #1904、safety case の保守（Kelly と McDermid, RESS 2001）。
- 実装の gap（`owns`）: Schuler と Zeller の checked coverage（ICST 2011）、pseudo-tested methods（Vera-Pérez ら, 2018）。
- 実装の trace と仕様の照合: Cirstea ら（SEFM 2024）、Howard ら（NSDI 2025）、Davis ら（VLDB 2020。費用を理由にやめた事例）。

## 確認が足りない書誌

GSN の文献（Kelly の学位論文、Weaver の論文）と Problem Frames の書誌は、メタデータを確認できていない。引用する前に確認する。
