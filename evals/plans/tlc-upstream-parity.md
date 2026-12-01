# TLC 上流監査の差分を再検査する

参照は上流監査 46688018215 と TLC 1.7.4 の固定 jar。上流入力を保存し、元と同じ設定を IR v2 で検査する。まず判定の差分 AssignmentNext と test55、および同じ状態数で生成数が異なる MinimalSetOfInitStates / MinimalSetOfNextStates を対象にする。差分ごとに Red を確認し、制御例と既存テストの挙動を照合する。

EWD840/MC06 では TLC が完全探索の前に時相チェックを開始し、idealis は先に到達した deadlock を報告している。TLC の検査間隔と deadlock の実在をそれぞれ確認し、両方の検査が独立して再現できる条件を調べる。

再検査は固定入力と固定 jar を使い、全件の監査後は既知差分と残る差分を記録する。初回監査の成果物は変更しない。

固定 TLC では EWD840/MC06 を同じ設定で `-lncheck final` にすると deadlock が先に報告され、78,376 distinct・1,860,752 generated・trace 8 状態で初回監査の idealis と一致した。deadlock の検査を無効にした対照では時相違反を報告した。監査では既定の結果を保持し、検出順の照合用に `-lncheck final` を1回追加する。判定・観測した trace 長・計数が一致した場合だけ `violation-order` と記録する。
