# UBNF frontend・package/import 再開記録

2026-12-07、基点 `ce26e97915faa65c706c0f90aad7e9769be71bba`。

## 確認した状態

- #111 の「Java / Rust の残作業を進める6列」（コメント 7446259321）を確認。
- #911 は CLOSED（2026-12-06）。#959、#1065、#1069 は OPEN。
- open PR は確認時点で #1079（別列）のみ。#959 の未 merge PR はない。
- `git ls-remote origin 'banto/*'` に前任の #959 実装ブランチは見つからない。
- p52 の `up-l3.kpYM/repo` は #911 の commit `b25d8c05`、`up-l3d.nen0/repo` は上記基点。後者には未追跡の `rust/target` があるため触れない。

## #959 の変更境界

- `rust/unlaxer-generator/src/packages/text.rs` の `Text` は Scalar / Units で JSON の UTF-16 を保持するが package 内部専用。
- `packages.rs` の `Resolver::read_with_errors` は非 scalar 本文を明示拒否し、公開 `read` は String を返す。
- `unlaxer-ubnf` の parser は `&str`、AST literal/import/setting は String、span は UTF-8 byte と CP。単なる reader の拒否撤去では成立しない。
- 必要なのは、非 scalar 本文・AST 値・source snapshot の lossless な経路。U+FFFD、疑問符、私用文字による代理解析は禁止。
- Java の SourceReader/FileSystemPort と受理集合を維持し、Java の内部 UTF-16 と stdio encoder の wire 置換を区別する。
- 共通比較は entry/unused/import、literal 使用有無、line/block comment、上位/下位/壊れた組/正常組、元位置を含む。
- 両 stdio、Java-host/native/Java flag CLI、deps resolve **および inspect**、raw cache/lock、部分生成物、既存 snapshot 有無を検証する。
- JDK17/21、Rust1.85、mutation、CI opt-in skip 0、追加時間の測定が必要。frontend 変更後は RustUbnfFrontendConformanceTest を rustConformance=true で実行する。

## 順序と共有ファイル

#959 の source 契約を確定してから #1065 の provenance を拡張する。#1069 の自己ホストは列2の回復 mapper 契約と整合させる。台帳・生成文書・README・workflow・opt-in 契約は merge 直前に最新 master を取り込んで更新する。未実装条件を残して close しない。

この記録は調査 checkpoint であり、実装・検証の完了を示さない。

## source 基盤の checkpoint

- `unlaxer-ubnf::source` に SourceText / SourcePoint / SourcePosition を追加。正常 UTF-16 pair と単独 unit を区別し、CP・UTF-16・CRLF の元位置と lossless slice を提供。
- `Resolver::read_source` を追加。既存 read の非 scalar 拒否は維持。package 本文、raw cache/lock 不変を共通 units fixture で検証。
- `positions.tsv` を Java の String API と Rust の source API で照合。
- Maven: PackageUtf16SourcePositionTest と RustUbnfFrontendConformanceTest、合計6 tests、failure/error/skip 0（JDK21、stable Rust）。
- Rust: utf16_source 1 test 成功、generator の package source reader test 成功。
- 未完了: lossless frontend/AST/snapshot 接続、CLI/inspect/stdio、JDK17/Rust1.85/mutation/CI、#1065、#1069。これだけで PR merge / issue close しない。
- ビルド出力は `$BANTO_WORK/target`。Maven の各 module target はその配下への symlink。ログは `$BANTO_WORK/utf16-maven.log` と `utf16-reader.log`。

## frontend 追加入口の checkpoint

- `parse_source(SourceText)` と `LosslessSourceSnapshot` を追加。非 scalar 本文は元の CP を直接読む lexer を通す。line comment の単独 unit を置換せず受理し、snapshot に元 units を保持。
- 内部 parser と parameter expansion の診断は SourceRef を借用し、元 CP から行・列を求める。通常 `parse(&str)` の入力コピーは増やしていない。
- 非 scalar source の byte span は `usize::MAX`、slice は CP 境界を使用。scalar source の既存 byte span は維持。
- 非 scalar literal は未対応として明示拒否。module loader、CLI、LSP はこの追加入口へまだ切り替えていない。
- 共通 Java/Rust fixture で comment 前後の grammar の元位置と snapshot 内容を検証。Maven 再実行は7 tests、failure/error/skip 0。Rust frontend 全52 tests 成功、その後の追加 source tests は3件成功。clippy --all-targets -D warnings 成功。
- 次は AST 文字列の表現拡張（少なくとも lexical literal、import path、設定・annotation 値）と lowering/inspect/stdio の境界。字句解析時の早期拒否を撤去するだけでは受け入れ条件を満たせない。
