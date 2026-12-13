---
name: build_dsl_with_unlaxer
description: UBNFからDSLの parser を生成する手順
volta:
  version: 2
  namespace: unlaxer
  locality: global
  applies_when: "UBNFからDSLの parser を生成するとき"
  requires:
    tools: [unlaxer__check, unlaxer__generate]
  min_role: MEMBER
---
# unlaxerでDSLの parser を生成する手順

1. 文法を書き、`unlaxer__check`（`target` は `rust`）で `portable` が `true` になるまで直す。書き方は skill `write_ubnf_grammar` を見る。
2. `unlaxer__generate` に `grammar` と `output` を渡す。`output` は新しく作るディレクトリの名前で、英数字・`_`・`-` の 64 文字までである。
3. 結果の `status` を見る。
   - `generated`: サーバの書き込み先の下の `output` に、Rust の module（`files` に並ぶファイル）を書いた。
   - `exists`: その名前のディレクトリがもうある。別の名前で呼ぶ。上書きはしない。
   - `rejected`: `check` の結果が付いている。1 に戻る。`@import` のある文法も、先を読まずにここで断る。ファイルを渡す `unlaxer generate` を使う。
   - `failed`: `check` は通ったが生成できなかった。何も書いていない。

書き込み先は、サーバを起動したときに `--output-root` で決まる。呼ぶ側はその外へ書かせることができない。Java の parser・プロジェクトのひな形・railroad 図は、`unlaxer serve` では作らない。手元の `unlaxer` の CLI を使う。
