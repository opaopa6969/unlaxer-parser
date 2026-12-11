# Live evaluator DAP（#1064）

構造巡回と独立した、明示 evaluator の協調実行契約。
Java は生成 adapter の `liveSession(Evaluator).serveStdio()`、Rust は生成
`dap::serve_live_stdio(Evaluator)` を入口にする。Java-host/native Rust の生成物は同一。
Java の入口には同じ revision の `unlaxer-dsl` runtime が必要である。
既存 `serve_stdio` / DAPLauncher は AST/token inspection のまま。

## 段階と hook

| 段階 | Java / Rust の契約 |
| --- | --- |
| 起動・停止 | `start(source, arguments)` が原文 CP span、label、文字列変数を持つ Stop を返す。`stopOnEntry`、同一 source の行 breakpoint を使用する。 |
| 実行 | `resume(command)` と有限時間の `tick()`。tick は Running / Stopped / Exited。continue は停止候補を進めて breakpoint 行まで走り、next / stepIn / stepOut の意味は評価器が command から決める。 |
| 協調 pause | reader と状態所有者を分け、実行中も要求を処理する。pause は有限時間で現在の Stop を返す。非協調の無限実行を強制停止する API ではない。 |
| capabilities | continue と起動は必須。next / stepIn / stepOut / pause / evaluate / setVariable / source は capability 集合への明示登録が必要。initialize は evaluate hover と変数変更を登録時だけ広告する。標準 DAP に個別広告欄のない要求は未登録なら failure。 |
| 観測 | 停止時だけ frame 0 / thread 1 / variablesReference 1 を提供。変数は名前順。source は明示登録時だけ launch snapshot を source hook に渡す（sourceReference 0、同じ正規化 path）。 |
| 失敗 | hook の要求失敗は評価器自身も状態を維持する契約。query / 不正 ID / 未サポート要求は停止位置・変数を保持する。tick 失敗は stderr → terminated → exited(1)、古い frame を消す。 |
| 順序・再起動 | response の後に event。実行と要求は1所有者が直列処理し、relaunch/disconnect は旧評価器を解放する。旧 worker の event は存在しない。失敗した file 読取は旧 session を保持する。 |
| 位置 | 既存 DocumentSnapshot / Snapshot の CP→UTF-16 変換。0/1-based、CRLF・非BMP。逆転・範囲外・CRLF 内部の Stop は拒否する。 |

live wire の seq は 1〜2^31−1、ID/reference と行番号は非負の32-bit整数値を使う。
既存 Java の数値比較に合わせ、1.0 や指数表記でも数値が整数なら受理する。
非整数・文字列・overflow は拒否し、要求失敗で実行を進めない。
不正な seq の failure 応答では `request_seq: 0` を使い、文字列や欠落値を応答へ流さない。

hook は有限時間で戻り、失敗時に状態を変更してはならない。副作用・call stack・stepIn/out の
対象言語の意味はアプリケーションが所有する。scope / AOT はこの明示 interface に接続し、
生成器が自動で評価器を発見するとは扱わない。conditional/function/data breakpoint、
stepBack、setExpression、loadedSources、複数 frame はこの段階では明示拒否する。

## 共通の独立期待値と実 protocol

`session.json` は入力 `😀a\r\nbc` の原文 CP と UTF-16 位置、capability、失敗 message を固定する。
`evaluator.java.txt` / `evaluator.rs.txt` は counter を実行する評価器で、tick ごとに変数が変わる。
AST node の index を live 評価と見なす実装ではない。

`LiveDapProtocolConformanceTest` は生成 Java、Java-host 生成 Rust、native 生成 Rust の
実 stdio へ同じ fixture を流す。0/1-based、entry/next/stepIn/stepOut、breakpoint/continue、
pause、実行中の frame/変数拒否、evaluate、変数変更、source、19種類の要求失敗・11種類の不正 envelope の拒否後の状態、
再起動、評価失敗、disconnect、hook 未登録時の capability と拒否を比較する。
response/event の順序と seq の単調増加も固定し、証跡は `target/live-dap-protocol.tsv` に出す。

既存の複合 Number / Identifier / quoted と明示 custom trace は
`ClassicTokenDapProtocolConformanceTest`、`GeneratedTokenDapProtocolConformanceTest`、
`ProjectedTokenDapProtocolConformanceTest`、`TokenTraceConformanceTest` の共通 oracle を使う。
Rust DAP の `token_protocol_shows_exact_budget_trace_and_never_a_partial_limit_or_unsupported`
は未宣言 custom の Unsupported と真の Limit に部分表示しないことを検証する。
Java の任意 Token collector と Rust の明示 complete 宣言の差は host 契約のまま維持する。
#866 の修正後の custom trace の予算境界は [trace 予算の実 DAP fixture](../trace-budget-dap/README.md)（#1076）で検証する。

```sh
RUSTUP_TOOLCHAIN=stable mvn -B -pl unlaxer-common,unlaxer-dsl -am test \
  -Dtest=LiveDapProtocolConformanceTest,ClassicDapProtocolConformanceTest,ClassicTokenDapProtocolConformanceTest,GeneratedTokenDapProtocolConformanceTest,ProjectedTokenDapProtocolConformanceTest,TokenTraceConformanceTest,DAPCompileVerificationTest,DAPNonBmpLineMappingTest,DAPGeneratorTest,CodegenSnapshotTest,SnapshotFixtureGoldenConsistencyTest \
  -DrustConformance=true -Dsurefire.failIfNoSpecifiedTests=false
RUSTUP_TOOLCHAIN=stable cargo test --locked --manifest-path rust/Cargo.toml -p unlaxer-dap
```

既存 VSIX の対象 backend 起動は `classic-ide` CI の Java/Rust packaged editor session で検証する。
IDE は既存の構造巡回 backend を起動する。live evaluator は対象アプリケーションの明示入口で
選ぶもので、TinyCalc の算術意味論を暗黙に追加するものではない。
