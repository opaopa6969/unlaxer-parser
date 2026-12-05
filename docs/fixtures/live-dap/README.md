# Live evaluator DAP — #1064 の実装・受け入れ計画

このファイルは実装前の調査記録であり、対応済みの機能を表すものではない。
`advanced-dap` は未対応のまま維持する。

## 確認済みの基盤

- Classic AST/token の共通 wire、失敗後の状態、UTF-16 座標は
  `ClassicDapProtocolConformanceTest`、`ClassicTokenDapProtocolConformanceTest`、
  `DapFailureConformance`、`DapLaunchStateConformance`、`DapWireConformance` を再利用する。
- Java の `runtimeVariables` は準備時の観測、`onBeforeStep` / `onAfterStep` は
  構造巡回 hook である。Rust の対応 hook も同じ境界にある。
  `continue` に評価器の停止・再開を担わせる実装はまだない。
- `tinycalc-vscode` は Java/Rust の backend 設定と Rust DAP executable 設定を持ち、
  `scripts/vsix-smoke.mjs` はパッケージ内の実 DAP 起動を検証する。
  現在の設定は明示的に構造巡回と記述されている。
- `token_trace.rs` の残差は列1の #866 が所有する。2026-12-06 の調査時点で OPEN。
  #1064 の trace 統合完了は、その修正の merge と共通 corpus の再検証を待つ。

## 実装する契約

1. 構造巡回と live session の入口を分ける。明示 evaluator のない起動で
   live capability を広告しない。生成 Java、Java-host Rust、native Rust の入口を揃える。
2. evaluator は原文 CP span、停止 frame、現在の変数、実行を進める操作を提供する。
   AST の index を進めただけで評価が進んだ扱いにしない。
3. continue は protocol reader を塞がず、pause / disconnect を受理できる。
   pause は evaluator の有限の協調停止点で停止する。実行中に古い frame を表示しない。
   relaunch / disconnect 後に旧 evaluator の停止通知を流さない。
4. next / stepIn / stepOut は明示 hook の対応 capability と一致させる。
   breakpoint は既存 source path 契約を使い、停止位置は原文 snapshot から UTF-16 に変換する。
5. evaluate / setVariable / source は明示 hook のみを使う。失敗した要求は停止位置・変数を
   保持し、未実装要求は成功に見せない。scope と AOT の自動接続は仮定しない。
6. 同一 fixture で Java/Rust の応答・event 順序、変数、CP→UTF-16、0/1 基底、
   CRLF・非BMP、誤った thread/frame/reference、失敗後の状態、再起動を比較する。
   両 Rust 生成 host の byte parity と実 stdio を検証する。
7. 複合 atom と明示 custom trace の実 leaf を比較し、未宣言 custom を拒否する。
   #866 の予算・不完全 trace の契約を再実装せず、その共通 oracle を利用する。
8. VSIX の Java/Rust 実 backend 起動を再検証し、共有台帳・CI は最新 master の取込み後に更新する。

## 完了の根拠

実装・共通 fixture・両版の実 protocol・両 Rust 生成 host・VSIX・CI の結果が揃うまで
#1064 は close しない。#866 の未完了を成功した構造巡回テストで代用しない。

## 変更前の基準検証（2026-12-06）

基準 master は `721a4b1f0f6318429391645245398e53d265fb65`。
次の実行は BUILD SUCCESS、57 tests / failures 0 / errors 0 / skipped 0。
Java/Rust の実 stdio、Rust の Java-host/native 生成比較を含む。
新しい live evaluator の実装・検証結果ではない。

```sh
RUSTUP_TOOLCHAIN=stable mvn -B -pl unlaxer-common,unlaxer-dsl -am test \
  -Dtest=ClassicDapProtocolConformanceTest,ClassicTokenDapProtocolConformanceTest,GeneratedTokenDapProtocolConformanceTest,ProjectedTokenDapProtocolConformanceTest,DAPCompileVerificationTest,DAPNonBmpLineMappingTest,DAPGeneratorTest \
  -DrustConformance=true -Dsurefire.failIfNoSpecifiedTests=false
```

#462/#463/#899/#900/#905/#938/#945 は GitHub でも CLOSED を確認した。
