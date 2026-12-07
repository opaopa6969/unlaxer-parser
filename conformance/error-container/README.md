# ErrorMessageParser の期待ヒントと成功コンテナ（#854）

Java `ErrorContainerParityTest`（`-DupdateErrorContainer=true` で再生成）が実測し、Rust
`rust/unlaxer-runtime/tests/error_container.rs` が照合する。`ErrorMessageParser.expected(m)` は
Rust の `Expr::Error(m)`、通常の constructor（入力を消費せずに成功し consumed 位置に幅0の
token を置く）は幅0の名前付き capture を返す parser に移す。列は consumed と matchOnly の
それぞれについて、成功なら `consumed:matched` と最終木の container（`開始:終了:message`）、
失敗なら `x` と最遠位置（その位置で期待ヒントが出れば `+hint`）。Java の DETAILED 診断は
先頭要素の失敗位置にも後続要素の期待候補を並べる（診断表示の既知差）ため、表はヒントの
parser に到達する形に限る。
