[English](./README.md) | [日本語](./README-ja.md)

---

```
                _
  _   _ _ __   | | __ ___  _____ _ __
 | | | | '_ \  | |/ _` \ \/ / _ \ '__|
 | |_| | | | | | | (_| |>  <  __/ |
  \__,_|_| |_| |_|\__,_/_/\_\___|_|
                              - parser
```

# unlaxer-parser

**3.3.0 is published** on [Maven Central](https://repo1.maven.org/maven2/org/unlaxer/unlaxer-parser/3.3.0/unlaxer-parser-3.3.0.pom) and [GitHub Releases](https://github.com/opaopa6969/unlaxer-parser/releases/tag/v3.3.0). See the [verified source, signatures, and consumer results](release/3.3.0-verification.json).
The development UBNF VSIX includes an in-editor [beginner catalog/help](unlaxer-dsl/ubnf-vscode/README.md).
開発版では JVM 不要の [Rust UBNF authoring server](docs/ubnf-authoring-lsp.md) を VSIX から選択できます。Java を既定に保ち、hover・completion・定義/参照・AST rename・outline/folding・linked editing・検証済み package source 表示に加え、FQN の修正候補、注釈の署名ヘルプ、セマンティックトークンを提供します。編集支援は共通実 stdio 10ケースと両バックエンドの VSIX で検証しています（#901）。実 stdio 135件＋navigation/package 39件、initialize/configure と profile metadata の62件（#895）、JSON-RPC の4231件（#994/#1001/#1005/#1033/#1031/#1052、Gson scalar/DTO 型変換・didOpen text/通知 uri の原表記・int overflow・全ClientCapabilities enum・request enum・通常 Integer DTO の stream/遅延変換・raw reader と有限deadlineの無応答を含む）を照合しています。診断通知は `version: 0` を含む params 全体を検証します。 #894 の限定修正は根の syntax failure と module URI/link 診断の全 JSON、成功 prefix の fallback hover を共通85ケースで検証します。 #1024 の段階実装で grammar ヘッダー（keyword・identifier・開き brace より前）の29件を追加し、共通114件を検査します。本文診断は #1048 で失敗時専用の parser graph replay に接続し、EOFコメント・parameterized規則・LF/CR/CRLF/非BMP・成功prefixを含む39件の全JSONを追加しました（syntax-status全153件）。import先本文は #1049 で UBNFMapper の失敗文面（root 失敗・残入力・mapper 値・資源上限）に揃え、共通34件の全JSONを追加しました（syntax-status全187件）。mapper値失敗・資源上限を含むfallback hover と編集権限は #1050 で Java の2つの parse（base と mapper）に分けて揃え、共通17件を追加しました（全204件）。#894 でhoverのみだった9件も全JSONに移し、module・package の再読込を加えて全205件をすべて全JSONで照合します。validator意味解析/classpath は #893、入力域・platform は #902 で継続します（親 #885/#886/#864）。

Generate a self-contained [language playground from UBNF](docs/ubnf-playground-ja.md), including UBNF's own meta-grammar.
Try UBNF grammar syntax, AST and CST in the [online UBNF playground](https://opaopa6969.github.io/unlaxer-parser/ubnf/).

**Java / Rust support.** Includes a native Rust UBNF generator, runtime, and LSP / DAP. See [support and production readiness](#java--rust-support-and-quality).

**Write a grammar, get a language — Parser + AST + Evaluator + LSP + DAP, all generated**

[![Maven Central](https://img.shields.io/maven-central/v/org.unlaxer/unlaxer-common)](https://central.sonatype.com/artifact/org.unlaxer/unlaxer-common)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](./LICENSE)
[![Java 21+](https://img.shields.io/badge/Java-21%2B-orange.svg)]()
[![Version](https://img.shields.io/badge/version-3.3.0-blue)]()

---

> **Latest release — 3.3.0**: Unicode 17 grapheme parsing and typed coordinates, source-preserving language composition, semantic queries, selectable token streams, and Java/Rust IDE support. Includes recursion limits and source-position/protocol fixes verified against shared corpora. See the [quality criteria](./docs/production-quality.md), [grapheme API](./docs/grapheme-coordinates.md), and [CHANGELOG](./CHANGELOG.md) for scope and compatibility notes. Java 21 and Java 17 artifacts remain separate. Historical note: **3.0.2 was never published to Maven Central**. For migrations from `2.x`, also see the [downstream drift warning](#downstream-drift-warning).

---

## Table of Contents

- [The Problem](#the-problem)
- [The Solution](#the-solution)
- [Quick Example](#quick-example)
- [What Gets Generated](#what-gets-generated)
- [Java / Rust Support and Quality](#java--rust-support-and-quality)
- [5-Minute Quick Start](#5-minute-quick-start)
- [Architecture](#architecture)
- [Bootstrap and Self-Hosting](#bootstrap-and-self-hosting)
- [Real-World Example](#real-world-example)
- [Downstream Drift Warning](#downstream-drift-warning)
- [API Deprecation Policy](#api-deprecation-policy)
- [Documentation](#documentation)
- [Why unlaxer?](#why-unlaxer)
- [Project Structure](#project-structure)
- [foundation-poisonpills Note](#foundation-poisonpills-note)
- [License](#license)

---

## The Problem

Building a DSL typically means writing and maintaining **6+ subsystems** by hand:

| Subsystem | Lines (approx.) |
|-----------|----------------|
| Lexer / Parser | 2,000+ |
| AST node types | 1,500+ |
| Parse-tree-to-AST mapper | 1,000+ |
| Evaluator / interpreter | 2,000+ |
| LSP server (completion, diagnostics, hover) | 2,500+ |
| DAP server (breakpoints, stepping, variables) | 1,500+ |
| **Total** | **10,000+** |

These subsystems are tightly coupled. A single grammar change cascades across all of them.

## The Solution

Write a **UBNF grammar** (~300 lines). Run the generator. Get everything.

```mermaid
flowchart TD
    Grammar[.ubnf grammar file]
    DSL["<b>unlaxer-dsl</b><br/>code generator"]
    Parsers["Parsers.java<br/>(parser combinators)"]
    AST["AST.java<br/>(sealed interfaces + records)"]
    Mapper["Mapper.java<br/>(parse tree -> AST)"]
    Eval["Evaluator.java<br/>(visitor skeleton)"]
    LSP["LSP server<br/>(completion, diagnostics, hover)"]
    DAP["DAP server<br/>(breakpoints, step, variables)"]

    Grammar --> DSL
    DSL --> Parsers
    DSL --> AST
    DSL --> Mapper
    DSL --> Eval
    DSL --> LSP
    DSL --> DAP
```

Implement evaluation in the `evalXxx` methods. Typed completion, external-language integration, and runtime debugging also need application providers or hooks. The generation examples below target Java.

---

## Quick Example

Here is a fragment from the [tinyexpression](https://github.com/opaopa6969/tinyexpression) UBNF grammar:

```ubnf
@mapping(BinaryExpr, params=[left, op, right])
@leftAssoc
@precedence(level=1)
NumberExpression ::= NumberTerm @left { AddOp @op NumberTerm @right } ;

@mapping(BinaryExpr, params=[left, op, right])
@leftAssoc
@precedence(level=2)
NumberTerm ::= NumberFactor @left { MulOp @op NumberFactor @right } ;

AddOp ::= '+' | '-' ;
MulOp ::= '*' | '/' ;
```

From this, unlaxer generates:

- A **parser** that handles operator precedence and left-associativity correctly
- A **`BinaryExpr` AST record** with typed `left`, `op`, `right` fields
- A **mapper** that preserves a scalar `left` and ordered `op` / `right` lists; the evaluator folds these lists from the left
- An **`evalBinaryExpr`** hook in the evaluator skeleton

---

## What Gets Generated

| You Write | unlaxer Generates |
|-----------|-------------------|
| Grammar rules (`::=`) | Parser combinators (`Parsers.java`) |
| `@mapping` annotations | AST sealed interfaces + records (`AST.java`) |
| `@left`, `@right`, `@op` captures | Parse-tree-to-AST mapper (`Mapper.java`) |
| `@leftAssoc` / `@rightAssoc` | Associativity structure (left fold in user evaluation) |
| `@root` | Entry point parser |
| (your grammar) | Evaluator skeleton with `evalXxx` hooks (`Evaluator.java`) |
| (your grammar) | LSP server (completion, diagnostics, hover) |
| (your grammar) | DAP server (breakpoints, stepping, variables) |

---

## Java / Rust Support and Quality

This repository provides Java and Rust implementations of **unlaxer Classic**, the stateful combinator runtime. The table describes **3.3.0**; these additions are not present in Maven 3.2.0.

| Area | Java | Rust Classic |
|---|---|---|
| UBNF generation | `CodegenMain` / Maven | Native `unlaxer generate`, or Java-hosted `generate --target rust` |
| Generated code | Parser, record AST, mapper, evaluator | Parser, enum AST, mapper, `Semantics` trait; five modules by default |
| Execution | JVM 21, or separate JVM 17 artifacts | Native / WASM; native execution needs no JVM |
| IDE | Generated LSP / DAP and extension hooks | Opt-in `--lsp` / `--dap`: stdio LSP and AST / token inspection |
| Distribution | Stable Maven Central artifacts | Repository path dependencies and Linux x86_64 CI artifacts; crates use `publish = false` |

**Java and Rust share documented [production quality criteria](docs/production-quality.md), covering source positions, Unicode, recursion limits, and IDE lifecycle.** Evaluate production use within the supported scope and resource limits against your grammar, workload, and deployment environment. This does not declare compatibility with every Java grammar or support for unimplemented features. Publication on crates.io and implementation quality are separate questions.

The evidence includes [CI](.github/workflows/maven.yml) on Rust 1.85 with Cargo test / fmt / Clippy, shared Java/Rust acceptance, rejection, AST and source-position corpora, Java-host/native generator agreement, [property-based differential tests](docs/property-based-testing.md) over seeded random grammars and inputs (Java versus native Rust, memo/diagnostics/cursor configurations, rollback/span/determinism/reconstruction invariants), actual stdio LSP/DAP exchanges, and release-binary smoke tests. Plain `mvn test` skips Rust conformance; enable `-DrustConformance=true` to reproduce it. Commands are in the [Rust README](rust/README.md).

The development branch targets **Java 21 and Rust 1.85**. The additions below are **not included in published 3.3.0 artifacts**. Feature-specific contracts and shared conformance tests are linked in the table; the ongoing [full-spec work](https://github.com/opaopa6969/unlaxer-parser/issues/111) is not a declaration of complete parity.

開発版の Java disk reader は、FIFO 等への差替えで停止しないため JNI を同梱します。
検証・配布対象は Linux x86_64、JDK17/21 とビルド環境に互換な libc です。ビルドには C compiler と JDK headers が必要で、jar は OS/CPU/ABI に依存します。
通常 parser・SourceReader 注入・公開済み3.3.0はこの変更の対象外です。詳細は [disk reader の配布契約](./docs/ubnf-disk-reader.md) を参照してください。


| Development area | Java / Rust behavior and contract |
|---|---|
| Grammar abstraction | [First-order parameterized rules](docs/parameterized-rules.md) such as `Token(p) ::= p Spacing ;` expand before validation into ordinary transparent rules with deterministic, shared names and original code-point spans. Arity, cycles in the parameterized call graph, expansion size (including arguments) and the nesting of the expansion across calls are rejected with positions; calls are recognized per grammar block, and existing checks such as `E-LEFT-RECURSION` apply to the expanded grammar. Grammars without such definitions parse unchanged. |
| Backreference arguments | [Value parameters](docs/call-by-value-arguments.md) such as `Body(=tag) ::= '>' Content '</' tag '>' ;` match their argument at the call and replay it at every use. They expand to the existing `CAPTURE_SCOPE` / `CAPTURE` / `SAME_AS` with binding names that UBNF cannot spell, so the value is scoped to the called rule, restored on every exit and never shared with a user capture. Because that scope restores every binding, a user `CAPTURE` in the body or arguments of such a rule, a `SAME_AS` named like a value parameter, and a written reference to an expansion name are rejected with positions; no runtime semantics are added. |
| Lexical tokens | [Unicode-pinned `CI('word')`](docs/case-insensitive-tokens.md), [atomic lexical scans](docs/classic-atomic-trivia.md), and [Classic sequence trivia](docs/classic-sequence-trivia.md) preserve case matching, quoted spaces, collected source, and CP ranges. |
| Runtime composition | [Transactional `NonOrdered`](docs/nonordered-runtime.md), [PEG assertions](docs/peg-assertions.md), [general Classic token modes](docs/classic-token-propagation.md), and [Tiny code-fence modes](docs/tiny-classic-modes.md) have shared acceptance, cursor, source, and rollback tests. [Cut and labeled failures](docs/cut-and-labeled-failures.md) (`COMMIT` / `LABEL` / `CATCH` in UBNF, `Commit` / `Label` / `CatchLabels` in Java, `commit` / `label` / `catch_labels` in Rust) stop backtracking and report the declared position and message instead of the farthest failure. A [FIRST-set lint](docs/auto-commit.md) reports the alternatives where a commit cannot change what a full-input parse accepts, and the opt-in `@autoCommit` rule annotation inserts those commits after parameterized rules are expanded, also in grammars with the built-in `@whitespace: javaStyle`. |
| Semantic predicates | [`@predicate('name')`](docs/semantic-predicates.md) accepts a rule's successful candidate only if a caller-registered pure condition returns true for its original text and code-point span; `false` rolls the candidate back so another alternative can match. Missing registrations and callback failures are explicit entry diagnostics (`predicate_missing` / `predicate_error`), never silent success. Generated Java (`parseWithPredicates`), Java-host Rust and native Rust (`parse_tree_detailed_with_semantic_predicates`) share one handwritten corpus. Unreleased; performance is not measured. |
| Capture and repetition | [Explicit nested boundaries](docs/nested-capture-boundaries.md) distinguish missing optionals and present empty lists through owned runtime snapshots. [Owned capture/replay](docs/owned-capture-replay.md) retains input, projected, or generated text with nested scopes, including [general UBNF syntax](docs/general-owned-capture-syntax.md). [Nullable repetitions](docs/nullable-repetition.md) and [separated lists](docs/nullable-separation.md) use the Classic progress contract. [Zero-bound repetitions](docs/zero-repetition.md) evaluate neither child nor terminator; historical negative `Zero`/`EOF` checks remain distinct. |
| Typed mapping | [Typed nested containers](docs/typed-nested-captures.md), [node/enum leaves](docs/nested-mapped-leaves.md), [mixed scalar variants](docs/nested-mixed-values.md), [shared fields](docs/nested-shared-fields.md), and [nested separated items](docs/nested-separated-captures.md) preserve recursive field shapes. [Enums and mixed values](docs/enum-values.md), [common fields](docs/common-fields.md), [checked i32 numeric captures](docs/numeric-captures.md), and [mapping-time `@typeof`](docs/typeof-constraints.md), including [nested constraints](docs/nested-typeof.md), preserve typed values and source positions. |
| AST projection | [Recursive transparent helpers](docs/recursive-helpers.md), [family projections](docs/family-projection.md), [associative projections](docs/associative-projection.md), and [preferred snapshots](docs/preferred-ast-snapshots.md) retain semantic children and candidate positions. Both generators reject [untransformed left recursion](docs/left-recursion.md). |
| Evaluation | [Automatic strategies](docs/evaluation-strategies.md) support literal, passthrough, conditional, binary arithmetic, and variable references with explicit conversions and short-circuit order. Regenerated automatic Java evaluators require `convertValue`; Rust outputs are fallible. |
| Parse failures and memoization | [Ordinary callback exceptions](docs/ordinary-parser-exceptions.md), [resource aborts](docs/resource-abort-publication.md), and [mixed Classic/PEG diagnostics](docs/prior-matched-diagnostics.md) have explicit recovery contracts. Detailed diagnostics report the [rule stack](docs/rule-stack-diagnostics.md) of the final error, outermost first with original code-point starts, in both runtimes and as LSP `relatedInformation`. Memoization defaults to OFF; [stateful failure keys](docs/stateful-failure-memo.md), [pure successful snapshots](docs/pure-success-memo.md), [bounded failure retention](docs/failure-memo-budget.md), and [bounded successful snapshots](docs/success-memo-budget.md) have shared tests. |
| Reuse | [Bounded snapshot and chunk caches](docs/incremental-cache.md) reuse unchanged snapshots and invalidate on edits, configuration, or external-state revisions. [`IncrementalParser`](docs/incremental-cache.md#編集後の増分解析) splices the unaffected subtrees of an edited document in both versions, and parses the whole text when a dependency range is unknown. Generated language servers still reparse edited documents in full. |
| IDE integration | [Ranged document changes and provider-backed rename, formatting, and code actions](docs/classic-rust-lsp.md#増分同期と編集要求), [cooperative request cancellation](docs/classic-rust-lsp.md#検証と残る差), [semantic tokens with full, delta, and range requests](docs/classic-rust-lsp.md#semantic-tokens), [single-initialize lifecycle](docs/classic-lsp-lifecycle.md), [syntax diagnostic positions](docs/classic-lsp-diagnostics.md), and [Java/Rust server selection in VS Code](docs/rust-vscode-launch.md) are tested through real protocol and editor clients. |

Migration details matter: `NonOrdered` uses declaration-order priority without permutation backtracking; PEG assertions and Classic match-only have different contracts; synthetic associative literal leaves require handling Rust `Option`. LSP clients change profiles through `unlaxer/configure`, and semantic-token providers that replace the default grammar coloring supply their own legend and data.

The supported nested mapping combinations are integrated on master with CI passing. [Nested combinations that both versions still reject](docs/typed-nested-captures.md#nested-の対応範囲と拡張先) (#693–#697) and the [production workload performance deadline](https://github.com/opaopa6969/unlaxer-parser/issues/197) remain open. Public CST mapping validates source ranges and bounds traversal as described in the [mapper contract](docs/public-mapper-cst.md). [REGEX retirement](docs/regex-retirement.md) removes DSL regex execution and the Java runtime adapter. Use `token NAME ::= expression;`; old declarations fail with `E-REGEX-RETIRED`. Published 3.3.0 is unchanged. See the [full-spec matrix](rust/FULL-SPEC.md) for implementation and verification status.

Both versions can [reuse parts of the CST after an edit](docs/incremental-cache.md#編集後の増分解析), but generated servers do not use this yet and parse an edited document again in full. DAP provides AST/token inspection and, through an explicit evaluator, [live suspension](rust/FULL-SPEC.md#classic-live-evaluator1064). Diagnostic wording and host-language extension APIs have documented differences. The [IDE inventory](docs/lsp-dap-ide-gap-inventory.md) distinguishes generated servers from handwritten downstream extensions.

Downstream `tinyexpression-rs` and `rustcodeblock` AOT exist on the separate **ubnfc** engine. Their results do not establish Classic Rust parity or production deployment history. See the [engine guide](docs/engine-selection-guide-ja.md) and [pinned downstream audit](rust/FULL-SPEC.md#下流tinyexpressionの現状監査2026-09-30).

---

## 5-Minute Quick Start

### 1. Add Maven dependencies

```xml
<dependencies>
    <dependency>
        <groupId>org.unlaxer</groupId>
        <artifactId>unlaxer-common</artifactId>
        <version>3.3.0</version>
    </dependency>
    <dependency>
        <groupId>org.unlaxer</groupId>
        <artifactId>unlaxer-dsl</artifactId>
        <version>3.3.0</version>
    </dependency>
</dependencies>
```

**Java 17 users** (for example Corretto 17): the artifacts above are built for Java 21
(class file major 65). Depend on the drop-in `-jdk17` builds instead — same groupId, version,
packages and classes, compiled with `--release 17` (major 61):

```xml
<dependency>
    <groupId>org.unlaxer</groupId>
    <artifactId>unlaxer-common-jdk17</artifactId>
    <version>3.3.0</version>
</dependency>
<dependency>
    <groupId>org.unlaxer</groupId>
    <artifactId>unlaxer-dsl-jdk17</artifactId>
    <version>3.3.0</version>
</dependency>
```

`unlaxer-dsl-jdk17` depends on `unlaxer-common-jdk17` only. Use one family, not both. If the
generated Java must also run on Java 17, pass `--java-release 17` to `CodegenMain` (it changes only
the Evaluator dispatch; see [unlaxer-dsl/README.md](unlaxer-dsl/README.md)).

### 2. Write a grammar

Create `src/main/resources/TinyCalc.ubnf`:

```ubnf
grammar TinyCalc {
  @package: com.example.tinycalc
  @whitespace: javaStyle

  token NUMBER = org.unlaxer.parser.elementary.NumberParser
  token EOF    = org.unlaxer.parser.elementary.EndOfSourceParser

  @root
  Formula ::= Expression EOF ;

  @mapping(BinaryExpr, params=[left, op, right])
  @leftAssoc
  @precedence(level=1)
  Expression ::= Term @left { AddOp @op Term @right } ;

  @mapping(BinaryExpr, params=[left, op, right])
  @leftAssoc
  @precedence(level=2)
  Term ::= Factor @left { MulOp @op Factor @right } ;

  Factor ::= Literal | '(' Expression ')' ;

  @mapping(NumberLiteral, params=[value])
  Literal ::= Digits @value ;
  Digits ::= NUMBER ;

  AddOp ::= '+' | '-' ;
  MulOp ::= '*' | '/' ;
}
```

### 3. Add the code generator plugin

```xml
<build>
    <plugins>
        <plugin>
            <groupId>org.codehaus.mojo</groupId>
            <artifactId>exec-maven-plugin</artifactId>
            <version>3.1.0</version>
            <executions>
                <execution>
                    <phase>generate-sources</phase>
                    <goals>
                        <goal>java</goal>
                    </goals>
                    <configuration>
                        <mainClass>org.unlaxer.dsl.CodegenMain</mainClass>
                        <arguments>
                            <argument>--grammar</argument>
                            <argument>${project.basedir}/src/main/resources/TinyCalc.ubnf</argument>
                            <argument>--output</argument>
                            <argument>${project.build.directory}/generated-sources/ubnf</argument>
                            <argument>--generators</argument>
                            <argument>AST,Parser,Mapper,Evaluator</argument>
                        </arguments>
                    </configuration>
                </execution>
            </executions>
        </plugin>
        <plugin>
            <groupId>org.codehaus.mojo</groupId>
            <artifactId>build-helper-maven-plugin</artifactId>
            <version>3.5.0</version>
            <executions>
                <execution>
                    <id>add-generated-sources</id>
                    <phase>generate-sources</phase>
                    <goals>
                        <goal>add-source</goal>
                    </goals>
                    <configuration>
                        <sources>
                            <source>${project.build.directory}/generated-sources/ubnf</source>
                        </sources>
                    </configuration>
                </execution>
            </executions>
        </plugin>
        <plugin>
            <groupId>org.apache.maven.plugins</groupId>
            <artifactId>maven-compiler-plugin</artifactId>
            <version>3.13.0</version>
            <configuration>
                <release>21</release>
            </configuration>
        </plugin>
    </plugins>
</build>
```

Add this under `<project>` in `pom.xml`. Registering the generated source root makes `mvn compile` compile the generated code too. For Java 17, also change the compiler `release` to `17`.

### 4. Generate code

```bash
mvn compile
```

This generates four files under `target/generated-sources/ubnf/com/example/tinycalc/`:

```
TinyCalcParsers.java    -- parser combinators
TinyCalcAST.java        -- sealed interface + records (BinaryExpr, etc.)
TinyCalcMapper.java     -- parse tree -> AST transformation
TinyCalcEvaluator.java  -- abstract evaluator with evalXxx hooks
```

### 5. Write the evaluator

Create `src/main/java/com/example/tinycalc/CalcEvaluator.java`.

```java
package com.example.tinycalc;

import com.example.tinycalc.TinyCalcAST.BinaryExpr;
import com.example.tinycalc.TinyCalcAST.NumberLiteral;

public class CalcEvaluator extends TinyCalcEvaluator<Double> {

    @Override
    protected Double evalBinaryExpr(BinaryExpr node) {
        double result = eval(node.left());
        for (int i = 0; i < node.op().size(); i++) {
            double right = eval(node.right().get(i));
            result = switch (node.op().get(i).strip()) {
                case "+" -> result + right;
                case "-" -> result - right;
                case "*" -> result * right;
                case "/" -> result / right;
                default -> throw new IllegalArgumentException("Unknown op: " + node.op().get(i));
            };
        }
        return result;
    }

    @Override
    protected Double evalNumberLiteral(NumberLiteral node) {
        return Double.parseDouble(node.value());
    }
}
```

### 6. Run it

Call the mapper from a `main` method in the same package.

```java
var ast = TinyCalcMapper.parse("1 + 2 * 3");
var result = new CalcEvaluator().eval(ast);
System.out.println(result);  // 7.0
```

See [docs/getting-started.md](./docs/getting-started.md) for the full walkthrough.

---

## Architecture

```mermaid
flowchart TD
    G[.ubnf grammar]
    Gen["code generation<br/>(unlaxer-dsl)"]
    Parsers["Parsers<br/>(combinator chain)"]
    AST["AST<br/>(sealed records)"]
    Mapper["Mapper<br/>(parse tree → AST)"]
    PT[Parse Tree]
    AT[AST Tree]
    Eval[Evaluator]
    LSP[LSP Server]
    DAP[DAP Server]

    G --> Gen
    Gen --> Parsers
    Gen --> AST
    Gen --> Mapper
    Parsers --> PT --> Mapper --> AT --> Eval
    AST -.-> AT
    Parsers --> LSP
    PT --> DAP
    AT --> DAP
    Eval -.-> DAP
```

See [docs/architecture.md](./docs/architecture.md) for the full pipeline, combinator catalog, and ParserIR design.

---

## Bootstrap and Self-Hosting

The UBNF grammar file `unlaxer-dsl/grammar/ubnf.ubnf` is itself written in UBNF, and unlaxer-dsl can run its own code generator over it. This self-application is **partial today**; here is exactly what is and isn't guaranteed:

- The **live implementation is the hand-written bootstrap** in `org.unlaxer.dsl.bootstrap` (`UBNFParsers`, `UBNFAST`, `UBNFMapper`). Production codegen (`CodegenMain` / `CodegenRunner`) imports these hand-written classes.
- The generator can regenerate a `UBNFParsers` from `ubnf.ubnf`, and the self-hosting tests confirm the generated source compiles and is structurally sound. The generated `UBNFParsers` currently checked in (under `bootstrap/generated/`) is a thin shim that **delegates back to the hand-written parser**; there is **no** generated `UBNFAST` or `UBNFMapper`.
- Because no generated `UBNFMapper` exists yet, the fixpoint tests (`SelfHostingTest`, `SelfHostingRoundTripTest`) reuse the hand-written `UBNFMapper` in both stages. As their own comments note, this is **not a true fixpoint** — what they guarantee is that generation is **deterministic** (stage-1 output == stage-2 output), not that a generated toolchain reproduces itself end to end.

UBNF describing UBNF and deterministic self-application of the parser generator are in place; a fully self-hosted pipeline (generated parser *and* generated mapper regenerating themselves) is not yet complete.

See [docs/architecture.md — Bootstrap](./docs/architecture.md#bootstrap-and-self-hosting) for details.

---

## Real-World Example

**[tinyexpression](https://github.com/opaopa6969/tinyexpression)** is a complete formula language built with unlaxer-parser.

- ~300-line UBNF grammar
- Variables, functions (`sin`, `cos`, `sqrt`, `min`, `max`), ternary operator, if/else, method declarations
- LSP support (completion, diagnostics, hover, go-to-definition)
- DAP support (breakpoints, stepping, variable inspection)
- Used in production

---

## Downstream Drift Warning

> **Warning**: Some of the following downstream projects were originally built against **unlaxer-parser 2.x**. API changes in `UBNFAST`, `UBNFMapper`, and the `CodegenMain` entry point may cause breakage; check each project's last-validated version before upgrading.

| Downstream project | Last validated against | Status |
|--------------------|----------------------|--------|
| [tinyexpression](https://github.com/opaopa6969/tinyexpression) | Current reactor version in CI; historical 3.0.4 | [Downstream CI](.github/workflows/maven.yml) tests a pinned Java downstream against the build under test (`p4-smoke`, mapper and LSP); this does not validate Classic Rust deployment |
| [onigiri-parser](https://github.com/opaopa6969/onigiri-parser) | 3.0.1 | `mvn compile` success ([#27](https://github.com/opaopa6969/unlaxer-parser/issues/27)) |
| [fraud-alert](https://github.com/opaopa6969/fraud-alert) | 2.8.0 | Unverified against 3.x |

Before upgrading, read the [2.x → 3.x migration guide](./docs/migration-2.x-to-3.x.md) ([JA](./docs/migration-2.x-to-3.x-ja.md)) and the [CHANGELOG](./CHANGELOG.md) `2.8.0 → 3.0.0` breaking changes section.

---

## API Deprecation Policy

Public API removals and renames go through at least **one minor version with an `@Deprecated` bridge** before the symbol is removed. The CHANGELOG marks every such change as **Breaking** in the version that deprecates it and the version that removes it. The 3.0.0 removals (`StringSource(String)`, `StringBase`, `WildCardStringTerninatorParser`, …) predate this policy; downstream feedback ([#27](https://github.com/opaopa6969/unlaxer-parser/issues/27), [#28](https://github.com/opaopa6969/unlaxer-parser/issues/28)) is why it now exists.

---

## Documentation

| Document | Description | Languages |
|----------|-------------|-----------|
| [図でわかる UBNF v2](./docs/ubnf-v2-illustrated-ja.md) | 宣言的 token、AST、grammar の部品化、capture と巻き戻しの図解入門 | [JA](./docs/ubnf-v2-illustrated-ja.md) |
| [Getting Started](./docs/getting-started.md) | Maven setup, first grammar, full walkthrough | [EN](./docs/getting-started.md) / [JA](./docs/getting-started-ja.md) |
| [UBNF Guide](./docs/ubnf-guide.md) | Full UBNF syntax, all annotations, feature matrix | [EN](./docs/ubnf-guide.md) / [JA](./docs/ubnf-guide-ja.md) |
| [Architecture](./docs/architecture.md) | Bootstrap pipeline, combinator catalog, ParserIR | [EN](./docs/architecture.md) / [JA](./docs/architecture-ja.md) |
| [Migration 2.x → 3.x](./docs/migration-2.x-to-3.x.md) | Breaking changes, replacements, pre-flight validation | [EN](./docs/migration-2.x-to-3.x.md) / [JA](./docs/migration-2.x-to-3.x-ja.md) |
| [Releasing](./docs/releasing.md) | Maven Central deploy, VSIX artifacts, tagged Releases | [EN](./docs/releasing.md) / [JA](./docs/releasing-ja.md) |
| [Parser Fundamentals](./unlaxer-common/docs/tutorial-parser-fundamentals-dialogue.en.md) | Core parser combinator concepts | [EN](./unlaxer-common/docs/tutorial-parser-fundamentals-dialogue.en.md) / [JA](./unlaxer-common/docs/tutorial-parser-fundamentals-dialogue.ja.md) |
| [UBNF to LSP/DAP Tutorial](./unlaxer-dsl/docs/tutorial-ubnf-to-lsp-dap-dialogue.en.md) | Full pipeline: grammar to IDE support | [EN](./unlaxer-dsl/docs/tutorial-ubnf-to-lsp-dap-dialogue.en.md) / [JA](./unlaxer-dsl/docs/tutorial-ubnf-to-lsp-dap-dialogue.ja.md) |
| [IDE / LSP / DAP gap inventory](./docs/lsp-dap-ide-gap-inventory.md) | IntelliJ・Eclipse の機能と LSP/DAP 標準・unlaxer 生成物の対応表、独自拡張の候補 | [JA](./docs/lsp-dap-ide-gap-inventory.md) |
| [Quick Start (5 min)](./unlaxer-dsl/docs/quickstart-dialogue.en.md) | Dialogue-format getting started guide | [EN](./unlaxer-dsl/docs/quickstart-dialogue.en.md) / [JA](./unlaxer-dsl/docs/quickstart-dialogue.ja.md) |
| [LLM Era and Unlaxer](./unlaxer-dsl/docs/llm-era-and-unlaxer-dialogue.en.md) | Why frameworks still matter in the age of LLMs | [EN](./unlaxer-dsl/docs/llm-era-and-unlaxer-dialogue.en.md) / [JA](./unlaxer-dsl/docs/llm-era-and-unlaxer-dialogue.ja.md) |

---

## Why unlaxer?

| | ANTLR | tree-sitter | PEG.js | **unlaxer** |
|---|---|---|---|---|
| Language | Java, C#, Python, ... | C + bindings | JavaScript | **Java / Rust** |
| Parser type | ALL(*) | GLR | PEG | **PEG + combinators** |
| AST generation | Manual | Manual | Manual | **Automatic** (from `@mapping`) |
| Evaluator skeleton | No | No | No | **Yes** |
| LSP generation | No | Partial (queries) | No | **Yes** |
| DAP generation | No | No | No | **Yes** |
| Grammar annotations | No | No | No | **Yes** (`@mapping`, `@leftAssoc`, `@eval`, ...) |
| Operator associativity | In grammar | In grammar | Manual | **`@leftAssoc` / `@rightAssoc`** |
| Zero dependencies | No | No | No | **Yes** (unlaxer-common) |
| Bootstrap / self-hosting | No | Yes | No | **Partial** (see bootstrap section) |

unlaxer is designed for Java / Rust teams who want to go from grammar to working IDE support with minimal boilerplate.

---

## Project Structure

```
unlaxer-parser/
  +-- unlaxer-common/     Core parser combinator library (zero dependencies)
  |     +-- src/          ~50 combinators, ~30 elementary parsers
  |     +-- docs/         Parser fundamentals tutorial
  +-- unlaxer-dsl/        Code generator: UBNF -> Parsers + AST + Mapper + Evaluator + LSP + DAP
  |     +-- grammar/      ubnf.ubnf (UBNF grammar definition)
  |     +-- src/          Bootstrap parsers, codegen pipeline, IR
  |     +-- docs/         UBNF tutorials, extension roadmap, ParserIR design
  +-- rust/               Rust frontend, generator, runtime, LSP / DAP, examples
  +-- spec-corpus/        Shared Java / Rust fixtures
  +-- docs/               Top-level guides (architecture, UBNF guide, getting started)
```

- **[unlaxer-common](./unlaxer-common/)** — Parser combinators inspired by RELAX NG. Infinite lookahead, backtracking, comprehensive logging. Pure Java, zero dependencies.
- **[unlaxer-dsl](./unlaxer-dsl/)** — Reads `.ubnf` grammar files and generates all the Java code you need.

---

## foundation-poisonpills Note

You may see the name `foundation-poisonpills` in other `org.unlaxer` material. It is **not** a parser module and **unlaxer-parser does not reference it** (there is no such dependency, test, or codegen fixture in this repository). It is a **separate project** — `org.unlaxer:unlaxer-foundation-poisonpills-parent`, in its own repository — and it is a general-purpose **fault-injection toolkit for Java**, unrelated to parsing or backtracking: you mark injection points with `Poisoned.trigger(...)` and lace them at runtime with "pills" such as `ThrowPill` (raise an exception) or `DelayPill` (inject latency) to test how gracefully code fails. Its CHANGELOG records a `1.0.0` release dated 2026-01-15; its parent POM is currently `1.2.0-SNAPSHOT`. **You do not need it** to build or use unlaxer-parser.

---

## License

MIT License. See [LICENSE](./LICENSE) for details.

## Contributing

Contributions are welcome. Please open an issue or pull request on [GitHub](https://github.com/opaopa6969/unlaxer-parser).

## Author

[opaopa6969](https://github.com/opaopa6969)

---

## MCP Server

unlaxer-parser is exposed as an **MCP (Model Context Protocol) server** on the [volta](https://github.com/opaopa6969/volta-mcp) facade at `https://mcp.unlaxer.org/mcp` under namespace **`unlaxer`**.

### Tools

| Tool | Description | Side effect |
|------|-------------|-------------|
| `unlaxer__validate` | Validate a UBNF grammar file | read |
| `unlaxer__generate` | Generate Parser/AST/Mapper/Evaluator code from UBNF | write (dry-run default) |
| `unlaxer__export_parser_ir` | Export Parser IR as JSON | read |
| `unlaxer__validate_parser_ir` | Validate a Parser IR JSON | read |
| `unlaxer__generate_railroad` | Generate railroad diagrams (SVG/PNG/markdown) | write |
| `unlaxer__convert_to_ebnf` | Convert UBNF to EBNF | read |
| `unlaxer__init` | Scaffold a new DSL project | write |

### Resources

- `unlaxer://spec` — Machine-readable capability spec (JSON)
- `unlaxer://guide` — Usage guide (markdown)
- `unlaxer://ubnf-guide` — UBNF syntax guide (markdown)

### Skills

- `write_ubnf_grammar` — How to write UBNF grammar
- `build_dsl_with_unlaxer` — How to build a DSL project with unlaxer

### Running locally

```bash
# Build first
mvn -pl unlaxer-dsl -am compile -DskipTests

# Start MCP server (default port 9228)
PORT=9228 node mcp/server.mjs

# Health check
curl http://127.0.0.1:9228/healthz
```

### volta participation

- Hostname: `unlaxer.unlaxer.org`
- Port: 9228
- Namespace: `unlaxer`
- Min role: MEMBER

See `docs/mcp/DESIGN.md` for the full design and `docs/mcp/STATUS.md` for deployment status.

## Classic と ubnfc の選び方

このリポジトリのコンビネータ実行系（**unlaxer Classic**）と、UBNF コンパイラ **ubnfc** のどちらを使うかの目安: [docs/engine-selection-guide-ja.md](docs/engine-selection-guide-ja.md)
