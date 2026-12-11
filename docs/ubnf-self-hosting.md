# UBNF Self-Hosting Milestone

> Historical record of how UBNF first generated itself.
> The current production setup lives under `unlaxer-dsl/ubnf-vscode/`
> (Maven-driven, integrated into the reactor build).

3.3.0 では、このメタ文法から [ブラウザ playground](ubnf-playground-ja.md) も生成できます。
生成された parser が入門6文法とメタ文法自身を読み取ることを Java/Rust/WASM のテストで確認します。
手書き bootstrap frontend を完全に置き換えたという意味ではありません。

## Fixpoint

`ubnf.ubnf` から生成した parser と mapper（第 1 世代）で `ubnf.ubnf` を読み、その AST から生成し直した
parser・AST・mapper（第 2 世代）は、第 1 世代と byte 単位で一致します（#1069）。

| | Java | Rust |
|---|---|---|
| テスト | `UbnfSelfHostingTest` | `rust/unlaxer-generator/tests/ubnf_self_hosting.rs` |
| 生成物 | AST・parser・mapper・evaluator（Java）と Rust target | Rust の 5 ファイル |
| 生成 AST から生成器の入力への変換 | `UbnfSelfHostingBridge` | 同じテストの中 |

`spec-corpus/ubnf-self-hosting/cases.json` では、手書き frontend と同じ AST になること、両言語の生成物が
同じ木と同じ code point 位置（CRLF・非 BMP・block comment を含む）を返すこと、不正入力を同じく拒否することを
確かめます。

製品の frontend は手書きのままです。次のものは `ubnf.ubnf` の対象外なので、生成版では置き換えられません。

- 引数付き規則（#701）。呼出しかどうかは、ファイル全体を先に読まないと決まらない。
- 手書き parser の診断の文言・期待候補と、[回復 API](ubnf-recovery.md)。
- AST にした後の処理（`@autoCommit` の書換え、REGEX 廃止の案内、範囲の検査）。

生成版は名前空間の途中の空白（`a. b.C`）も許すので、手書き frontend より少し広く受理します。

## Summary

The UBNF code generators can process `unlaxer-dsl/grammar/ubnf.ubnf`
(UBNF defining its own syntax) and produce **all six artifact types**
that unlaxer ships:

| Generator | Output |
|---|---|
| `Parser` | `UBNFParsers.java` — class-based parser combinators |
| `AST` | `UBNFAST.java` — sealed interface + record AST |
| `Mapper` | `UBNFMapper.java` — Token → AST mapping |
| `Evaluator` | `UBNFEvaluator.java` — abstract visitor over AST |
| `LSP` | `UBNFLanguageServer.java` — full Language Server Protocol implementation |
| `DAP` | `UBNFDebugAdapter.java` — full Debug Adapter Protocol implementation |

Issue: opaopa6969/unlaxer-parser#4
Initial milestone commit: 890b831 (2026-04-12)

## Why it matters

This is the moment unlaxer crosses the **bootstrap threshold**: the tool
is now expressive enough to specify itself. Concretely:

- The hand-written bootstrap `UBNFParsers` / `UBNFAST` / `UBNFMapper`
  in `org.unlaxer.dsl.bootstrap` and the versions
  that the generators produce lead to the same output from `ubnf.ubnf` ([Fixpoint](#fixpoint)).
- Three previously non-existent artifacts — `UBNFEvaluator`,
  `UBNFLanguageServer`, `UBNFDebugAdapter` — pop out of the same
  pipeline. They power the `.ubnf` IDE experience documented under
  `unlaxer-dsl/ubnf-vscode/`.

## Production build

The reactor build now produces the UBNF VSIX automatically:

```bash
mvn -B package
# → unlaxer-dsl/ubnf-vscode/target/ubnf-lsp-0.1.0.vsix
```

Internally:

```mermaid
flowchart TD
    Ubnf[ubnf.ubnf]
    Gen["target/generated-sources/ubnf/org/unlaxer/dsl/bootstrap/generated/<br/>UBNFLanguageServer.java<br/>UBNFLspLauncher.java"]
    Jar["target/ubnf-lsp-server.jar (fat jar)"]
    Dist[server-dist/ubnf-lsp-server.jar]
    Vsix[target/ubnf-lsp-0.1.0.vsix]

    Ubnf -- "mvn generate-sources" --> Gen
    Gen -- "mvn package — shade" --> Jar
    Jar -- "antrun copy" --> Dist
    Dist -- "mvn verify — npm install + vsce package" --> Vsix
```

## UBNFLanguageServer features

The generated LSP exposes:

1. **Keyword completion** — 36 UBNF keywords (`grammar`, `token`,
   `@root`, `@mapping`, `@whitespace`, `@interleave`, `@backref`,
   `@typeof`, `@scopeTree`, `@leftAssoc`, `@rightAssoc`,
   `@precedence`, `::=`, `;`, …).
2. **Parse diagnostics** — a one-character failure range, stable code
   `ULX-PARSE-001`, expected tokens/hints/parsers, and the deepest matched rule.
   The structured values are also placed in LSP `Diagnostic.data`, so an editor,
   code action, or LLM can consume the same repair contract shown to a person.
3. **Semantic tokens** — keywords, operators, numbers, strings, and identifiers colored from the grammar, with extension hooks.
4. **Hover** — "Valid UBNF" or the same actionable parse message used by diagnostics.
5. **Grammar-Guided Programming hooks** — extension points for custom
   completions, diagnostics, definition jumps, semantic tokens, and
   server capabilities (`additionalCompletionItems()` etc.).

## UBNFEvaluator

Abstract visitor with one `eval*()` method per AST node type, sealed
`switch` dispatch via pattern matching, plus `DebugStrategy` and
`StepCounterStrategy` interfaces for DAP integration.

## UBNFDebugAdapter

Full DAP server with:

- Token-level and AST-level stepping
- Line-based breakpoints
- Variables view (AST node types, source spans, runtime probes)
- Launch / attach configuration

## Reproducing the bootstrap manually

The reactor build is the supported path. If you ever need to regenerate
the artifacts by hand (e.g. to inspect them under `target/` without
running shade/vsce), use:

```bash
cd /path/to/unlaxer-parser
mvn -B -pl unlaxer-dsl/ubnf-vscode generate-sources
# generated files appear under
#   unlaxer-dsl/ubnf-vscode/target/generated-sources/ubnf/
```
