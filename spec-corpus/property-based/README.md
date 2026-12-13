# property-based 差分テストの固定 corpus（#705）

`PropertyBasedParityTest` がランダム文法の前に毎回再生する。仕組みと再現手順は
[docs/property-based-testing.md](../../docs/property-based-testing.md)。

`known-differences.json` の `[]` は PBT の除外登録がないことだけを表す。
repo 全体の host 別期待値・skip・未対応は [既知差台帳](../../docs/parity-ledger.md) で追跡する。

- `regressions.json`: 縮小した再現例と、memo の実行経路を必ず通すための anchor。
  各 entry は `id`、`grammar`（1 行の UBNF。文法名と `@package` は実行時に置き換える）、
  `inputs`、任意の `note` / `issue` / `expectedRejection` / `overBudget`（手数の上限を超えるので
  観測しない入力。過不足なく書く。#739）。失敗したテストが
  `unlaxer-dsl/target/property-based-parity.json` に出した entry は、`id` / `grammar` /
  `inputs` をそのまま写せば追加できる。
- `known-differences.json`: 既知差。各 entry は追跡 issue と理由を必須とし、
  finding の種別（`kind`）と、任意で文法・詳細の正規表現で対象を限定する。除外件数は
  テストの `[pbt] ... excludedKnown=` に毎回出る。修正したら entry を削除する。
- `ubnfc-known-differences.json`: ubnfc を 3 つ目の oracle にしたとき（`scripts/pbt-ubnfc.sh`、#1056）
  だけ読む既知差。形は `known-differences.json` と同じで、`issue` の代わりに ubnfc の意図した差の
  `decision`（`D-NNN`、pin した ubnfc の `fixtures/classic/differences.json` で確かめる）を書ける。
  driver の観測の差（kind が `ubnfc-rust:` / `ubnfc-java:`）は、差が出る backend を `backends`
  （`["rust"]`、`["rust", "java"]`）に書く。有効な backend ごとに使われたかを数える（#1156）。
- `ubnfc-pin.env`: ubnfc の repository と commit の pin。更新手順は
  [docs/property-based-testing.md](../../docs/property-based-testing.md) の「ubnfc を 3 つ目の oracle にする」。

期待値は持たない。比べるのは Java と native Rust の観測値どうし、設定どうし、および
docs に書いた不変条件である（ubnfc の oracle では、Classic の観測値と ubnfc の観測値）。
