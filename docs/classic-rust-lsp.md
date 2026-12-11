# Classic Rust LSP

[#451](https://github.com/opaopa6969/unlaxer-parser/issues/451) は Classic の生成 grammar を stdio LSP で使う入口を追加する。
[#111](https://github.com/opaopa6969/unlaxer-parser/issues/111) の full-spec と
[#384](https://github.com/opaopa6969/unlaxer-parser/issues/384) の IDE 統合はこの入口だけでは完了しない。
core `unlaxer-runtime` に JSON 依存を追加せず、transport は `unlaxer-lsp` に分離する。

Java-host と native の両方で `generate --target rust --grammar example.ubnf --output src/generated --lsp`
を指定する。通常の生成は従来どおり5ファイル、`--lsp` は `mod.rs` に LSP module を追加して
6番目の `lsp.rs` を生成する。既存 output 保護と `--check` は同じで、手書きコードを上書きしない。
利用側 Cargo manifest に次の依存を追加する（path は checkout に合わせる）。

```toml
[dependencies]
unlaxer-runtime = { path = "/path/to/unlaxer-parser/rust/unlaxer-runtime" }
unlaxer-lsp = { path = "/path/to/unlaxer-parser/rust/unlaxer-lsp" }
```

```rust
mod generated;
fn main() -> std::io::Result<()> {
    std::process::exit(generated::lsp::serve_stdio_status()?);
}
```

## 通信・文書契約

Content-Length は UTF-8 **bytes**。ASCII/CRLF headers を検証し、header 8 KiB、32行、body 4 MiB
で打ち切る。重複・非数値・過大 length、切れた frame、非 UTF-8 charset は I/O failure として
接続を終了する。長さが正しい壊れた JSON には ParseError (-32700) を返し、次の frame を処理する。
request ID は整数または文字列。未知の request は MethodNotFound (-32601)、notification に response は返さない。

initialize/initialized/shutdown/exit と didOpen/didClose、全文または範囲つきの didChange を扱う。
shutdown 後はすべての request を InvalidRequest (-32600) で拒否し、exit 以外の
notification を無視する。Java の生成 launcher は subclass の独自 request もこの境界で保護する。
exit は client が stdin を閉じる前に transport と所有 worker を終了する。
stdio main は shutdown 後の exit を status 0、shutdown 無しの exit と exit 無しの EOF を status 1 にする（#508）。
Java の `launchStdio()` と生成 Rust の `serve_stdio_status()` はこの status を返し、
`System.exit` / `std::process::exit` は main 側が適用する。
Rust の既存 `serve_stdio() -> io::Result<()>` は埋め込み互換の入口として残し、終了コードを適用する main は `serve_stdio_status()` を選ぶ。
独自 backend の場合は `Server::serve_stdio()` 後の `Server::exit_code()` で同じ status を得る。
Java server の `exit()` / `exitStatus()` や `launch(InputStream, OutputStream)` は埋め込み host を終了しない。
後者は完了 future を返し、exit 時に入力を閉じて worker を解放するが、出力の所有権は caller に残す。
既存の `launch()` は非同期の入口を維持する。UBNF VSIX の main は `launchStdio()` の status を適用する。

変更は開いている文書の増加 version と非空 contentChanges が必要で、記述順に適用する（[増分同期](#増分同期と編集要求)）。
空 changes、古い/負の version、未 open 文書の変更は無視する。Java 生成 LSP も同じ判定を行う。close は保持文書と version を捨て、空 diagnostics を publish する。
Java の既存 ParseResult.errorOffset/consumedLength/totalLength は UTF-16 のまま維持する。
Rust runtime の CP spans は transport の外で UTF-16/LSP Position に変換し、non-BMP と CR/LF/CRLF、
EOF を保持する。サロゲート途中・line 外の completion position は空応答であり、キーワードに戻らない。
syntax diagnostic の end は Unicode scalar 全体を覆い、CRLF の中間を endpoint にしない。
診断の expected/message は各 parser の診断であり、任意文法で文章が完全一致する保証はない。

languageProfile の canonical TSV、grammar/root entry の検査、InvalidParams (-32602)、
experimental.languageProfile の identity は共通 LanguageProfile/Selection を使う。
SUPPORTED/PARTIAL のローカル能力だけを使い、EXTERNAL はホストが実 operation を登録した場合だけ有効にする。
profile ファイルを選ぶだけで provider はインストールされない。VALIDATE 非対応時は空 diagnostics、
COMPLETION/HOVER 非対応時は空/null応答になる。

## typed editor / provider

生成された `backend()` は grammar syntax validation と既存 Java 生成器と同じ keyword completion を提供する。
アプリケーションは `Backend` を実装して `Server::new(backend)` へ渡せる。`complete(snapshot,cursor)` の
cursor と edit spans は CP。返す Completion は元 Snapshot を含み、URI/source/version 不一致や無効な範囲は捨てる。
`editor_completions(snapshot,cursor,prefix_span,result)` は既存 EditorParseResult と retained SemanticModel を利用し、
PARTIAL のまま候補・expected types・status・prefix replacement を返す。strict AST を捏造しない。
prefix_span は言語側が指定する。Rust で Java Character の Unicode identifier category を近似して決めない。

`language_queries(snapshot)` は明示的な immutable region/project/provider binding を返す。
`query_capabilities()` は登録済み operation、`query_parameters()` はその言語の prefix/name などを渡す。
Java の `languageQueries` / `languageQueryCapabilities` / `languageQueryParameters` と同じ境界で、
LanguageQueries::view が ownership、host/project/provider の source/version、閉じた delimiter、edit の逆写像を検証する。
completion は host UTF-16 TextEdit と additionalTextEdits、region/state/version を返す。
hover と definition も実 provider を呼び、別文書の definition はその文書の Snapshot で range を変換する。
未登録時は keyword/typed hook と grammar hover を使う。登録した binding が missing/stale/failed の場合は空応答。

## 増分同期と編集要求

生成 Classic LSP は Java/Rust とも `textDocumentSync=2`（Incremental）を広告し、登録済み provider の編集を
rename / formatting / codeAction の標準応答へ接続する（#1061、3.3.0 公開後）。
UBNF authoring server は別の文書 service であり、この契約の対象外（従来どおり Full sync）。

**didChange** — 各 change の `range` は、その前までの change を適用した本文の UTF-16 位置を指す。`range` のない
change は全文置換で、以後の change の基準になる。行末を越えた `character` は LSP 3.17 のとおり行末へ丸める
（CRLF の中間には入らない）。存在しない行、開始が終了より後ろの範囲、サロゲート対の中間、負の値、`text` のない
change が1つでもあれば通知全体を拒否し、本文・版・診断を変えない。このとき client の本文は先へ進んでいるため、
全文置換か再 open までは後続の範囲つき change も拒否する（古い本文へ誤って適用しない）。古い版の通知は無視するだけで
この状態にはならない。受理後は全文を再解析する。部分 CST の再利用は行わない。`rangeLength` は使わない。

**編集要求** — `languageQueryCapabilities` / `query_capabilities` に登録し、profile が許可した操作だけを広告する。
application の `languageQueries` / `language_queries` が返す provider を呼び、結果は既存の source map と host 本文の
検査を通す。付加する operation parameter は次のとおり。

| 要求 | capability | 追加 parameter | 応答 |
|---|---|---|---|
| `textDocument/rename` | `renameProvider` | `newName` | 唯一の候補の編集を `WorkspaceEdit` で返す。それ以外は `null` |
| `textDocument/formatting` | `documentFormattingProvider` | `tabSize`、`insertSpaces`（指定時） | FORMAT provider を持つ全 region の編集を `TextEdit[]` で返す。cursor は 0 |
| `textDocument/codeAction` | `codeActionProvider` | `rangeStart`、`rangeEnd`（host の CP） | 編集を持つ候補を `quickfix` の `CodeAction` で返す。region は範囲の先頭で選ぶ |

client が `workspace.workspaceEdit.documentChanges` を宣言すれば版付き `documentChanges`、なければ `changes` を返す。
未登録・許可外・未 open・不正な位置や範囲、region なし、FAILED / TIMEOUT / UNAVAILABLE / UNSUPPORTED、古い応答、
衝突や body 外の編集は、部分的に適用せず空応答（rename は `null`、他は `[]`）にする。formatting は FAILED の region だけを
除き、provider の失敗・複数候補・衝突では全体を空にする。PARTIAL の編集は返す。`newName` の欠落は InvalidParams（-32602）。
codeAction の `context.only` は `quickfix` か空文字を含むときだけ応答する。rename の候補検証、複数文書の編集、
prepareRename、range/on-type formatting、codeAction/resolve は提供しない。

Java の独自 document service が生成側の handler を置き換える場合は `languageQueryTransports()` で接続済み操作を狭める。
[edits.json](fixtures/classic-lsp/edits.json) の同期25件・編集要求40件と乱択120件を `ClassicLspEditConformanceTest` が
生成 Java/Rust の実 stdio に流し、各版の診断を同じ本文の新規 open（全文再解析）と照合する。

## Semantic tokens

Both generated servers advertise `full: {"delta": true}` and `range: true`
([#535](https://github.com/opaopa6969/unlaxer-parser/issues/535),
[#1063](https://github.com/opaopa6969/unlaxer-parser/issues/1063)).

### 文法からの自動色付け

既定の token は文法の解析結果から作る。文書全体の解析で確定した終端を、その終端の種類だけで分類するので、
文字列の中のキーワードのような、文脈の異なる同じ綴りを誤って色付けしない。

| 終端 | 型 |
|---|---|
| literal・`CI('...')`（先頭が英字・`_`・非ASCII） | `keyword` |
| literal（先頭がそれ以外） | `operator` |
| 組み込み `NumberParser` | `number` |
| 組み込み `IdentifierParser` | `variable` |
| 組み込みの引用符つき文字列 | `string` |

- legend は `valid`・`invalid`・`keyword`・`operator`・`number`・`string`・`variable`、modifier はなし。
  先頭の2つは、以前の legend を使う provider の添字を変えないために残す。
- 上の表にない終端（`token X ::= ...`、`UNTIL`、文字クラス、利用者の custom parser など）とコメントは色付けしない。
  文字列の token は行末で分け、1 token を1行に収める。
- **構文エラーが残る文書は `data: []`**。TextMate などの静的な色付けに戻り、直すと次の要求で復帰する。
  解析1回の終端が 65,536 を超える文書も空になる。
- Java は `additionalSemanticTokenData(uri, content)` の既定実装、Rust は `GrammarBackend` の `semantic_tokens` /
  `semantic_tokens_legend` が担う。手書きの `Backend` は trait の既定（`valid` / `invalid`、空の data）のままで、
  生成した `backend()` へ委譲すると同じ色付けになる。
- 独自の legend を広告した場合、その legend に名前のない型は出さない。

### full / delta / range

- 開いている文書への full と delta は、成功するたびに server 全体で一意の `resultId` を返す。
- delta の `previousResultId` が、その文書の最新の `resultId` なら `edits` を返す。編集は 5 整数の組を単位とする
  高々1件で、共通の前後を除いた範囲だけを置き換える。差がなければ `edits: []`。
- 古い・未知・別文書の `previousResultId`、close 後に開き直した文書、`unlaxer/configure` の後は、期限切れとして
  全 data を返す。`previousResultId` がない delta は `-32602`。
- provider の失敗と不正な data は `-32603`。前の `resultId` は有効なままで、復帰後の delta の起点に使える。
- range は全体を計算し、範囲と交差する token だけを符号化し直す。`resultId` を返さず、delta の起点も変えない。
  行末・文書末を越える位置は丸め、逆順の範囲は空になる。
- 開いていない文書は、いずれも `resultId` のない `{"data":[]}`。

[semantic-token-delta.json](fixtures/classic-lsp/semantic-token-delta.json) が両版共通の入力と独立期待値。
`ClassicSemanticTokenDeltaConformanceTest` は、生成した Java と Rust の実 stdio に同じ15件の色付けと7つの編集手順を流し、
さらに乱択80回の編集で、delta を適用した結果・full・range を照合する。

### 独自の token

Applications override both hooks for nonempty tokens:

```rust
fn semantic_tokens_legend(&self) -> unlaxer_lsp::SemanticTokensLegend {
    unlaxer_lsp::SemanticTokensLegend {
        token_types: vec!["word".into(), "emoji".into()],
        token_modifiers: vec!["declaration".into()],
    }
}
fn semantic_tokens(
    &mut self,
    snapshot: &unlaxer_runtime::source::Snapshot,
) -> Result<Vec<u32>, String> {
    // Example for the complete source "<😀x>!": emoji at UTF-16 column 1,
    // then x at column 3. Real providers compute data from this exact snapshot.
    if snapshot.text == "<😀x>!" {
        Ok(vec![0, 1, 2, 1, 1, 0, 2, 1, 0, 0])
    } else {
        Ok(vec![])
    }
}
```

This hook uses the existing Java `additionalSemanticTokenData(uri, content)`
encoding, **not CP spans**: groups are `[deltaLine, deltaStart, UTF16Length,
tokenTypeIndex, modifierBits]`. Java custom legends use
`configureAdditionalCapabilities`; Rust legends use the public struct above.
The legend selected at initialize validates subsequent data. Language profiles currently have no semantic-token
operation, so this hook remains available under a profile just as in Java.

Tokens must be ordered. Zero-length tokens retain the existing Java raw-hook
behavior and do not count as overlapping spans. `initialize` saves the client capabilities
`textDocument.semanticTokens.multilineTokenSupport` and
`overlappingTokenSupport` (missing/false means unsupported). With multiline
support, length may span line terminators and the absolute UTF-16 endpoint
must be a valid document boundary. Without it, length extending past a line
is interpreted at that line's end, as specified by
[LSP 3.17](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/#textDocument_semanticTokens).
The encoded raw length is preserved; the client applies that clipping rule.
Overlapping effective spans require overlapping support. CR/LF/CRLF are line
terminators; endpoints cannot bisect CRLF or a supplementary scalar.
All fields must fit LSP `uinteger` (0 through 2147483647), token type must also
be below 65536, and type/modifier indices must exist in the advertised legend.
Both transports build UTF-16 line/boundary indices in O(source + tokens), so
overlap does not cause repeated scans of source prefixes. Invalid provider
data or explicit provider failure returns InternalError (-32603), preserving
the document and the ability to serve later requests. This differs from an
unopened/closed document or a successful empty provider, which returns
`{"data":[]}`. Java's legacy `null` hook result remains an empty success.

The immutable Rust Snapshot supplies URI, text and accepted version. Each
request calls the hook again; only the latest result of an open document is
kept, as the base of its next delta. Accepted changes reach the next call, while
stale versions and rejected ranged edits preserve the old source. Close
removes it; reopening may restart the version. Shutdown rejects these requests
with -32600 before invoking hooks. Existing lifecycle behavior is retained:
Both transports reject requests before initialize with -32002; see the
[shared lifecycle and configure migration](classic-lsp-lifecycle.md).

[semantic-tokens.json](fixtures/classic-lsp/semantic-tokens.json) is the shared
30-case oracle for actual nonempty hooks, custom legends, supplementary
characters, CR/LF/CRLF, malformed data and provider failure. It also covers
all four multiline/overlap capability combinations, omitted capabilities,
and token types 65535/65536 against a real 65537-entry custom legend. The Java21
`ClassicSemanticTokensConformanceTest` starts real generated Java and Rust
stdio servers, compares both Rust generation hosts byte for byte, and checks
version transactions, close/reopen, profile selection and shutdown/exit.

## 検証と残る差

[positions.tsv](fixtures/classic-lsp/positions.tsv) の独立期待値18件を Java/Rust の生成 server の実 stdio frame で検証する。
Java/native Rust の6 artifact は一致し、生成 Rust server を実 compile/run する。
[providers.jsonl](fixtures/classic-lsp/providers.jsonl) の6件を Java generated LanguageServer と Rust transport に渡して、
local/foreign definition、hover、completion edits、invalid UTF16、delimiter を共通期待値で照合する。
Rust はさらに typed partial/source/version/range 不一致を検証する。

```sh
CARGO_INCREMENTAL=0 cargo test --locked --manifest-path rust/Cargo.toml -p unlaxer-lsp
mvn -pl unlaxer-common,unlaxer-dsl -am test \
  -Dtest=ClassicLspProtocolConformanceTest,ClassicLspEditConformanceTest,ClassicSemanticTokensConformanceTest,ClassicSemanticTokenDeltaConformanceTest,LSPQueryConsumerTest,LSPNonBmpOffsetTest,LSPProfileInitializationTest,RustUbnfFrontendConformanceTest \
  -DrustConformance=true -Dsurefire.failIfNoSpecifiedTests=false
```

開発版の Java 生成 launcher と Rust `serve_stdio` / `serve_cancellable` は入力受信と要求実行を分離する。
要求・文書通知は順に実行し、`$/cancelRequest` だけは受信側で要求 ID に対応するトークンを設定する。
実行待ちの要求は provider を呼ばずに中断し、実行中の組み込み／生成 parser は次の解析境界で中断する。
キャンセル応答は元の ID と `-32800`。完了との競合では通常結果かキャンセルエラーのいずれか1回だけを返す。
未知 ID・完了後のキャンセルは無視し、別要求や後続要求へトークンを引き継がない。
通知自体には要求 ID がないため、didOpen/didChange の解析を要求キャンセルで取り消すことはない。
EOF/exit では実行中と実行待ちの通常要求を中断し、worker を終了する。initialize/configure/shutdown は終了順序を維持する。
Rust の借用ストリーム用 `serve` は従来の同期 API であり、同時受信が必要なら `serve_cancellable` を使う。
任意の利用者コードの強制停止は行わない。解析境界へ戻らない provider は Java `ParseCancellation.check()`、
Rust `cancellation::is_cancelled()` で協調し、外部 I/O には利用者が期限を設ける。
Java の拡張 API が返す非同期 provider future は、次の要求の dispatch を塞がず、キャンセルを伝播する。
他スレッドへの解析トークンの自動伝播は行わない。Rust の Backend hook は同期 API のままである。
[共通キャンセル fixture](fixtures/classic-lsp/cancellation.json) と `ClassicLspCancellationConformanceTest` が、
両生成ホストの生成物一致、実 Java/Rust stdio、実行中・開始前・完了競合・未知 ID・EOF/exit、
後続要求・文書版・絵文字を含む UTF-16 診断位置を有限期限で検証する。
開発版では[同一snapshotの構文cache](incremental-cache.md)をJava/Rustで提供し、編集後は全文解析する。[部分CSTの編集再接合](incremental-cache.md#編集後の増分解析)のLSPへの接続は未対応である。DAP は [AST / token inspection](classic-rust-dap.md) に対応する。
provider runtime の対応と protocol method の実装は別であり、親 issue は残す。
TinyExpression/ubnfc の LSP や Java サーバー起動で Classic Rust LSP の完了を代用しない。
root retry と性能 freeze の方針は変更しない。

Typed language diagnostics use `Backend::language_queries` and the shared
`Provider::diagnostics` API. The server publishes each mapped diagnostic under
its owning URI and exact UTF-16 snapshot range, preserving compiler metadata in
`Diagnostic.data`. Open/change/save refresh the source host's contribution;
close removes only that host, preserving other formulas' shared dependency
diagnostics. Invalid/stale project bindings are rejected and logged. See
`docs/language-query-forwarding.md` for the immutable Project contract and the
real-javac Java/Rust lifecycle oracle.

## Catalog の自動接続

開発版の生成サーバーは `@catalog` の context と対象 capture から completion/hover を選ぶ（#1058）。
明示 provider が優先し、元 UTF-16 range を返す。設定・衝突・失敗の契約と共通 stdio fixture は
[catalog metadata](catalog-metadata.md) を参照。
