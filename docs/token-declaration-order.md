# token 宣言と規則の並び（#1215）

Classic UBNF では、grammar 内を import → 設定 → token 宣言または規則宣言の順に読む。
token 宣言と規則宣言は交互に置いてよい。規則のあとにも token 宣言を受け付ける案を選ぶ。
規則の近くに、その規則で使う token をまとめたい用途に対応するためである。
従来の token を先に集めた並びも受理し、`token ::= 'a';` も名前が token の規則として扱う。
最初の規則以降では `tokenized` のように token で始まる規則名も従来どおり規則として扱う。
先頭の token 宣言列では、空白なしの `tokenA ::= ...` を token A と読む旧互換動作を保つ。

AST の tokens と rules は、それぞれソース上の宣言順を保つ。
token を前に集めても各一覧の順序を変えなければ、生成物は同じになる。
ソース位置は移動前の実際の宣言位置を保持する。
Java / native の生成器・check・authoring LSP に共通の frontend で適用する。

Classic（このリポジトリ）を正本とし、受け付ける側の ubnfc には
[対応 issue #301](https://github.com/opaopa6969/ubnfc/issues/301) を設けた。
ubnfc 側の対応はその issue で追跡する。

## 実装と回帰試験

Java は token 宣言と規則を同じ反復で読み、宣言の選択では解析フレームを増やさない。
これにより、既存の規則本体の深さ上限を保つ。native の診断再現用 graph も
Java の構造から再生成し、この選択を同じように扱う。
Rust は `token` の次に識別子がある場合だけ token 宣言として読み、
`token ::= 'a';` を規則として扱う。
Java は先頭の token 宣言列を従来どおり読み、その後は規則を先に試す。
空白なしの旧形式 `tokenA = ...` の Java 互換動作も保つ。
自己ホスト用文法でも同じ順に選択し、生成した Java / Rust の frontend でも共通入力を比較する。

`spec-corpus/token-declaration-order.json` を生成器・check・authoring LSP で共有する。
規則のあと、交互の配置、従来の `=`、コメントと Unicode、複数 grammar を含み、
Java / Rust の AST・生成物の並べ替え前後の一致を確かめる。
ソース位置は共通入力の全ノードについて、LF / CRLF の両方で比較する。
import → 設定の順序と、宣言開始後に設定を置けない制約は、共通の拒否入力で検証する。

## 性能の確認（2026-12-31、p52）

Java の宣言選択の構造を変更したため、従来の並びで前後を測定した。
同一のビルドに対し、変更前の `UBNFParsers` だけを別の classpath の先頭に置く条件と、
変更後の条件を比較した。比較元は `55e0480e`、変更後は `2323dd91`（先頭の token 宣言列を保持した実装）。
JDK 21.0.13.1、`-Xms512m -Xmx512m`、各条件 3 JVM。
入力は `grammar Bench { @ubnf: v2 ... }` の中に
`token T0 ::= CHAR_RANGE('0','9')+;` から T19 までを置き、
続けて `R0 ::= T0;` から R19 までを置いたもの。
毎回 `UBNFMapper.parse` の戻り値を volatile フィールドに保存した。

各 JVM は 15 秒ウォームアップし、300 回の解析を 5 組測定した。
最初の 2 組も追加のウォームアップとして除き、残る 3 組 × 3 JVM の中央値を比較した。
共有マシンの負荷が大きいため、解析スレッドの CPU 時間を
`ThreadMXBean.getCurrentThreadCpuTime()` でも測定した。

| 1 解析あたりの中央値 | 変更前 | 変更後 |
| --- | ---: | ---: |
| 解析スレッド CPU 時間 | 20.323 ms | 20.285 ms |
| 実時間（共有マシン負荷の影響あり） | 35.836 ms | 26.153 ms |

この入力では CPU 時間の悪化を観測しなかった（約 0.2% 減で、ほぼ同等）。
実時間には大きな揺れがあり、一般的な高速化を示す結果とはしない。

## 手元の検証（2026-12-31）

- Rust 1.85.0 と導入済み stable 1.100.1 の全 workspace 試験は最終コードで成功。
  stable の rustfmt と clippy も成功。
- 最終コードの frontend・source・自己ホスト・recovery・コメントの共通試験は、
  `-DrustConformance=true` で 14 件成功、失敗・skip ともに 0 件。
  ソース位置の LF / CRLF 証跡は 88 行（ヘッダーを除く）。
- authoring は追加した token 配置を含む validator 139 入力が一致。
  全体 19 試験のうち、既存の 64 MiB import ケースだけ Java の応答待ち 480 秒で失敗した。
  他の検証後に単独で再実行しても同じ 480 秒でタイムアウトし、未解消として残す。
- 全 module Maven では、変更していない共通モジュールの
  `NestedLongestChoiceTest`（30 秒）と `MemoResourceDepthTest`（120 秒）がタイムアウトした。
  再試験で MemoResourceDepthTest は 3 件成功。NestedLongestChoiceTest は一度再びタイムアウトしたが、
  他の検証後の最終再試験で 3 件成功した（28.2 秒、skip 0）。
  残りの module の通常試験は、surefire の失敗・エラーが 0 件。
  JDK 17 用 module の試験は、JDK 21 上では POM の既定設定で skip される。
- CLI 比較は初回 12 試験中 11 件成功。regex の 1 件は 900 秒でタイムアウトしたが、
  単独再試験は成功した（571.7 秒、失敗・skip 0）。
- 軽量 preflight（chrome-flags・ledger・workflow・evidence）は成功。
  JDK 17、xvfb-run、Rust 1.85.0 の rustfmt / clippy、最新版 stable 1.101.0 は未導入。
  AGENTS.md に従いネットワークから自動導入せず、未検証として扱う。

## 統合への引き継ぎ

[PR #1221](https://github.com/opaopa6969/unlaxer-parser/pull/1221) は draft で提出した。
上記の未解消項目を確認し、統括の統合ブランチで CI を 1 回実行してから merge する。
この作業では CI と merge を行わず、issue #1215 は開いたままにする。
merge 後の作業結果コメントは統括側で行う。

#1212 など他の frontend 変更と統合する際は、統合後の Java から
`rust/unlaxer-generator/src/authoring/failure/bootstrap-graph.json` を再生成し、
共通 frontend・source・authoring の試験で一致を確認する。
