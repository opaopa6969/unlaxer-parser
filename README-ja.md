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

**4.0.0 を公開しました**。[Maven Central](https://repo1.maven.org/maven2/org/unlaxer/unlaxer-parser/4.0.0/unlaxer-parser-4.0.0.pom) と [GitHub Releases](https://github.com/opaopa6969/unlaxer-parser/releases/tag/v4.0.0) から取得できます。3.3.0 の利用者は修正が要るメジャー版です。[移行の手順](docs/migration-after-3.3.0.md)を参照してください。[公開元・署名・利用者側の検証の記録](release/4.0.0-verification.json)もあります。
UBNF VSIX には、画面内で学べる [はじめの一歩・catalog/help](unlaxer-dsl/ubnf-vscode/README.md) を追加しています。
JVM 不要の [Rust UBNF authoring server](docs/ubnf-authoring-lsp.md) を VSIX から選択できます。Java を既定に保ち、hover・completion・定義/参照・AST rename・outline/folding・linked editing・検証済み package source 表示に加え、FQN の修正候補、注釈の署名ヘルプ、セマンティックトークンを提供します。編集支援は共通実 stdio 10ケースと両バックエンドの VSIX で検証しています（#901）。実 stdio 135件＋navigation/package 39件、initialize/configure と profile metadata の62件（#895）、JSON-RPC の4231件（#994/#1001/#1005/#1033/#1031/#1052、Gson scalar/DTO 型変換・didOpen text/通知 uri の原表記・int overflow・全ClientCapabilities enum・request enum・通常 Integer DTO の stream/遅延変換・raw reader と有限deadlineの無応答を含む）を照合しています。診断通知は `version: 0` を含む params 全体を検証します。 #894 の限定修正は根の syntax failure と module URI/link 診断の全 JSON、成功 prefix の fallback hover を共通85ケースで検証します。 #1024 の段階実装で grammar ヘッダー（keyword・identifier・開き brace より前）の29件を追加し、共通114件を検査します。本文診断は #1048、import先本文は #1049 で UBNFMapper の失敗文面（root 失敗・残入力・mapper 値・資源上限）に揃え、共通34件の全JSONを追加しました（syntax-status全187件）。fallback hover と編集権限は #1050 で Java の2つの parse（base と mapper）に分けて揃え、共通17件を追加しました（全204件）。#894 でhoverのみだった9件も全JSONに移し、module・package の再読込を加えて全205件をすべて全JSONで照合します。validator の意味解析と Java class の判定は #893 で接続し、手書き91件を両実 stdio で照合します。位置・文字分類・文書 URI・起動失敗は #902 で揃えました。Linux x64 以外の検証は #1116 で継続します（親 #885/#886/#864）。

書いた文法から [言語の playground を生成](docs/ubnf-playground-ja.md) できます。UBNF 自体の文法も入力にできます。

**Java / Rust 対応。** Rust 単独の UBNF 生成 CLI、runtime、LSP / DAP を提供します。[対応範囲と本番利用の判断](#java--rust-の対応範囲と品質)を参照してください。

**文法を書くだけで言語が手に入る — Parser + AST + Evaluator + LSP + DAP をすべて自動生成**

[![Maven Central](https://img.shields.io/maven-central/v/org.unlaxer/unlaxer-common)](https://central.sonatype.com/artifact/org.unlaxer/unlaxer-common)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](./LICENSE)
[![Java 21+](https://img.shields.io/badge/Java-21%2B-orange.svg)]()
[![Version](https://img.shields.io/badge/version-4.0.0-blue)]()

---

> **最新リリース — 4.0.0**: Java と Rust が、共通 corpus の文法を同じように受理・拒否・診断します。意味の条件（`@predicate`）、引数つきの規則、cut とラベルつきの失敗、編集後の増分解析、全構文木、scope を使う IDE 支援、JVM 不要の文法編集サーバーを追加しました。`REGEX` を廃止し、一部の生成される型が変わります。[移行の手順](docs/migration-after-3.3.0.md)に沿って再生成してください。[CHANGELOG](./CHANGELOG.md)・[品質基準](./docs/production-quality.md)も参照してください。Java 21 と Java 17 用の artifact は別配布です。履歴上の注意: **3.0.2はMaven Centralに公開されていません**。`2.x`からの移行は[downstreamドリフト警告](#downstream-ドリフト警告)も確認してください。

---

## 目次

- [課題](#課題)
- [解決策](#解決策)
- [クイックサンプル](#クイックサンプル)
- [生成されるもの](#生成されるもの)
- [Java / Rust の対応範囲と品質](#java--rust-の対応範囲と品質)
- [5分クイックスタート](#5分クイックスタート)
- [アーキテクチャ](#アーキテクチャ)
- [Bootstrap と自己ホスティング](#bootstrap-と自己ホスティング)
- [実例](#実例)
- [Downstream ドリフト警告](#downstream-ドリフト警告)
- [ドキュメント](#ドキュメント)
- [なぜ unlaxer なのか？](#なぜ-unlaxer-なのか)
- [プロジェクト構成](#プロジェクト構成)
- [foundation-poisonpills について](#foundation-poisonpills-について)
- [ライセンス](#ライセンス)

---

## 課題

DSL を構築するには、通常 **6つ以上のサブシステム** を手作業で書き、保守する必要があります：

| サブシステム | 行数（概算） |
|-----------|----------------|
| レキサー / パーサー | 2,000+ |
| AST ノード型 | 1,500+ |
| パースツリーから AST へのマッパー | 1,000+ |
| エバリュエータ / インタプリタ | 2,000+ |
| LSP サーバー（補完、診断、ホバー） | 2,500+ |
| DAP サーバー（ブレークポイント、ステッピング、変数） | 1,500+ |
| **合計** | **10,000+** |

これらのサブシステムは密結合しています。文法を1箇所変更するだけで、すべてに変更が波及します。

## 解決策

**UBNF 文法**（約300行）を書いて、ジェネレータを実行するだけ。すべてが手に入ります。

```mermaid
flowchart TD
    Grammar[.ubnf grammar file]
    DSL["<b>unlaxer-dsl</b><br/>code generator"]
    Parsers["Parsers.java<br/>(パーサーコンビネータ)"]
    AST["AST.java<br/>(sealed interface + record)"]
    Mapper["Mapper.java<br/>(パースツリー → AST)"]
    Eval["Evaluator.java<br/>(ビジターのスケルトン)"]
    LSP["LSP server<br/>(補完、診断、ホバー)"]
    DAP["DAP server<br/>(ブレークポイント、ステップ、変数)"]

    Grammar --> DSL
    DSL --> Parsers
    DSL --> AST
    DSL --> Mapper
    DSL --> Eval
    DSL --> LSP
    DSL --> DAP
```

評価の意味は `evalXxx` メソッドで実装します。型補完・外部言語連携・実行時デバッグには、用途に応じた provider や hook の接続も必要です。以下の生成例は Java 向けです。

---

## クイックサンプル

以下は [tinyexpression](https://github.com/opaopa6969/tinyexpression) の UBNF 文法の一部です：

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

この文法から、unlaxer は以下を生成します：

- 演算子の優先順位と左結合性を正しく処理する**パーサー**
- 型付きの `left`、`op`、`right` フィールドを持つ **`BinaryExpr` AST レコード**
- 単一の `left` と出現順の `op` / `right` リストを保持する**マッパー**（評価器が左から畳み込む）
- エバリュエータスケルトン内の **`evalBinaryExpr`** フック

---

## 生成されるもの

| あなたが書くもの | unlaxer が生成するもの |
|-----------|-------------------|
| 文法規則 (`::=`) | パーサーコンビネータ (`Parsers.java`) |
| `@mapping` アノテーション | AST sealed interface + record (`AST.java`) |
| `@left`、`@right`、`@op` キャプチャ | パースツリーから AST へのマッパー (`Mapper.java`) |
| `@leftAssoc` / `@rightAssoc` | 結合性に対応する構造（左結合の評価は利用側で畳み込む） |
| `@root` | エントリポイントパーサー |
| （あなたの文法） | `evalXxx` フック付きエバリュエータスケルトン (`Evaluator.java`) |
| （あなたの文法） | LSP サーバー（補完、診断、ホバー） |
| （あなたの文法） | DAP サーバー（ブレークポイント、ステッピング、変数） |

---

## Java / Rust の対応範囲と品質

このリポジトリは、状態付きコンビネータ実行系 **unlaxer Classic** の Java 版と Rust 版を提供します。以下は **4.0.0** の対応状況です。

| 項目 | Java | Rust Classic |
|---|---|---|
| UBNF からの生成 | `CodegenMain` / Maven | Rust 単独の `unlaxer generate`、または Java host の `generate --target rust` |
| 生成物 | parser・record AST・mapper・evaluator | parser・enum AST・mapper・`Semantics` trait。通常は5 module |
| 実行環境 | JVM 21、または別 artifact の JVM 17 | native / WASM。native 実行時に JVM は不要 |
| IDE | 生成 LSP / DAP と拡張 hook | opt-in `--lsp` / `--dap`。stdio LSP と AST / token inspection |
| 配布 | Maven Central の安定版 | repo 内の path dependency と CI の Linux x86_64 artifact。crate は `publish = false` |

**Java/Rust共通の[本番品質基準](docs/production-quality.md)を設け、位置・Unicode・再帰上限・IDE lifecycleを検証しています。** 対応範囲内の本番採用は、記載した資源制限と、使う文法・負荷・対象環境での検証を前提に判断してください。全Java文法との互換性や未対応機能を含む無条件のproduction-ready宣言ではありません。crates.io 公開の有無と実装品質は別の軸です。

品質の根拠は [CI](.github/workflows/maven.yml) の Rust 1.85 による Cargo test / fmt / Clippy、Java/Rust 共通 corpus の受理・拒否・AST・ソース位置比較、Java host/native generator の生成一致、seed 付きランダム文法・入力による [property-based 差分テスト](docs/property-based-testing.md)（Java と native Rust、memo・診断・cursor 設定間、rollback・span・決定性・原文再構成の不変条件）、実 stdio LSP/DAP 通信、release バイナリ smoke です。通常の `mvn test` では Rust conformance は skip されるため、再検証には `-DrustConformance=true` が必要です。再現手順は [Rust README](rust/README.md) にあります。

4.0.0 では、[`CI('word')` のUnicode固定比較](docs/case-insensitive-tokens.md)をJava/Rust両方に実装しています。JDKのUnicode版による差とJavaの誤った枝刈りを解消します。

同じく 4.0.0 の追加として、規則注釈 [`@predicate('name')`](docs/semantic-predicates.md) で、呼出し側が名前で登録した純粋な条件を規則の候補（原文と code point 範囲）に適用できます。`false` は候補を巻き戻して次の候補へ進み、未登録や callback の失敗は `predicate_missing` / `predicate_error` の明示診断になります。Java 生成 parser（`parseWithPredicates`）、Java host の Rust 生成物、native Rust 生成物（`parse_tree_detailed_with_semantic_predicates`）を同じ手書き期待値で検証しています。性能は未測定です。

IDE と解析の再利用では、次の機能を Java/Rust 両方に実装しています。いずれも 4.0.0 の追加です。

- [上限付きの snapshot / chunk cache](docs/incremental-cache.md)。内容の変わらない文書の解析結果を使い回し、編集・設定変更・外部状態の更新で無効にします。
- 生成 LSP の[範囲つきの変更通知と、登録済み provider の rename / formatting / code action](docs/classic-rust-lsp.md#増分同期と編集要求)、[文法からの色付けと semantic tokens の full / delta / range](docs/classic-rust-lsp.md#semantic-tokens)、[要求単位の協調キャンセル](docs/classic-rust-lsp.md#検証と残る差)。
- AST / token のステップに加えて、利用者が明示した evaluator を停止・再開する [live DAP](rust/FULL-SPEC.md#classic-live-evaluator1064)。

次は Java/Rust とも未対応です。

- 編集後の[増分解析](docs/incremental-cache.md#編集後の増分解析)の生成サーバーへの接続。編集した文書は、両版の生成サーバーとも全文を解析し直します。
- [nested capture の一部の組合せ](docs/typed-nested-captures.md#nested-の対応範囲と拡張先)。両版とも生成時に拒否します。

診断の文言とホスト言語ごとの拡張 API には、文書に記した差があります。全 Java 文法との互換性は保証しません。残る境界の一覧は [full-spec 対応表](rust/FULL-SPEC.md) と [IDE 棚卸し](docs/lsp-dap-ide-gap-inventory.md) を参照してください。

下流の `tinyexpression-rs` と `rustcodeblock` AOT は実在しますが、別 engine の **ubnfc** による実装です。その成果を Classic Rust の全面互換性や本番実績の証拠とは扱いません。[engine の選び方](docs/engine-selection-guide-ja.md)と[固定 revision の監査](rust/FULL-SPEC.md#下流tinyexpressionの現状監査2026-09-30)を参照してください。

---

## 5分クイックスタート

### 1. Maven 依存関係を追加

```xml
<dependencies>
    <dependency>
        <groupId>org.unlaxer</groupId>
        <artifactId>unlaxer-common</artifactId>
        <version>4.0.0</version>
    </dependency>
    <dependency>
        <groupId>org.unlaxer</groupId>
        <artifactId>unlaxer-dsl</artifactId>
        <version>4.0.0</version>
    </dependency>
</dependencies>
```

**Java 17 の利用者**（例: Corretto 17）: 上の artifact は Java 21 向け（class file major 65）です。
代わりに差し替え可能な `-jdk17` 版に依存してください。groupId・version・package・クラスは同じで、
`--release 17`（major 61）でコンパイルしています。

```xml
<dependency>
    <groupId>org.unlaxer</groupId>
    <artifactId>unlaxer-common-jdk17</artifactId>
    <version>4.0.0</version>
</dependency>
<dependency>
    <groupId>org.unlaxer</groupId>
    <artifactId>unlaxer-dsl-jdk17</artifactId>
    <version>4.0.0</version>
</dependency>
```

`unlaxer-dsl-jdk17` は `unlaxer-common-jdk17` だけに依存します。2 系統を混ぜないでください。
生成 Java も Java 17 で動かす場合は `CodegenMain` に `--java-release 17` を渡します
（変わるのは Evaluator の dispatch だけ。[unlaxer-dsl/README.ja.md](unlaxer-dsl/README.ja.md)）。

### 2. 文法を書く

`src/main/resources/TinyCalc.ubnf` を作成します：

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

### 3. コードジェネレータプラグインを追加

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

`pom.xml` の `<project>` 内に追加します。生成先を source root に登録することで `mvn compile` が生成コードもコンパイルします。Java 17 では compiler の `release` も `17` に変更してください。

### 4. コードを生成

```bash
mvn compile
```

`target/generated-sources/ubnf/com/example/tinycalc/` 配下に4つのファイルが生成されます：

```
TinyCalcParsers.java    -- パーサーコンビネータ
TinyCalcAST.java        -- sealed interface + record (BinaryExpr など)
TinyCalcMapper.java     -- パースツリー -> AST 変換
TinyCalcEvaluator.java  -- evalXxx フック付き抽象エバリュエータ
```

### 5. エバリュエータを書く

`src/main/java/com/example/tinycalc/CalcEvaluator.java` を作成します。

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

### 6. 実行する

同じ package の `main` メソッドから呼び出します。

```java
var ast = TinyCalcMapper.parse("1 + 2 * 3");
var result = new CalcEvaluator().eval(ast);
System.out.println(result);  // 7.0
```

詳細なウォークスルーは [docs/getting-started-ja.md](./docs/getting-started-ja.md) を参照してください。

---

## アーキテクチャ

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

詳細なパイプライン、コンビネータカタログ、ParserIR 設計については [docs/architecture-ja.md](./docs/architecture-ja.md) を参照してください。

---

## Bootstrap と自己ホスティング

UBNF 文法ファイル `unlaxer-dsl/grammar/ubnf.ubnf` 自体が UBNF で記述されており、unlaxer-dsl は自身のコードジェネレータをこれに対して実行できます。この自己適用は**現時点では部分的**です。保証されること・されないことを正確に記します：

- **live 実装は手書きの bootstrap** である `org.unlaxer.dsl.bootstrap`（`UBNFParsers`、`UBNFAST`、`UBNFMapper`）です。本番の codegen（`CodegenMain` / `CodegenRunner`）はこれら手書きクラスを import します。
- ジェネレータは `ubnf.ubnf` から `UBNFParsers` を再生成でき、自己ホスティングテストは生成ソースがコンパイル可能で構造的に妥当であることを確認します。現在チェックインされている生成版 `UBNFParsers`（`bootstrap/generated/` 配下）は、手書きパーサーへ**委譲するだけの薄い shim** です。生成版の `UBNFAST` / `UBNFMapper` は**存在しません**。
- 生成版 `UBNFMapper` がまだ無いため、fixpoint テスト（`SelfHostingTest` / `SelfHostingRoundTripTest`）は両 stage で手書き `UBNFMapper` を再利用します。テスト自身のコメントが認めているとおり、これは**真の fixpoint ではありません** — 保証されるのは生成が**決定的**であること（stage 1 の出力 == stage 2 の出力）であって、生成されたツールチェーンが端から端まで自身を再生成できることではありません。

要するに、「UBNF が UBNF を記述する」ことと「パーサージェネレータの決定的な自己適用」は実現済みですが、完全に自己ホスティングされたパイプライン（生成パーサー**および**生成マッパーが自身を再生成する）はまだ完成していません。

詳細は [docs/architecture-ja.md — Bootstrap](./docs/architecture-ja.md#bootstrap-と自己ホスティング) を参照してください。

---

## 実例

**[tinyexpression](https://github.com/opaopa6969/tinyexpression)** は、unlaxer-parser で構築された完全な数式言語です。

- 約300行の UBNF 文法
- 変数、関数（`sin`、`cos`、`sqrt`、`min`、`max`）、三項演算子、if/else、メソッド宣言
- LSP サポート（補完、診断、ホバー、定義へのジャンプ）
- DAP サポート（ブレークポイント、ステッピング、変数インスペクション）
- 本番環境で使用中

---

## Downstream ドリフト警告

> **警告**: 以下の downstream プロジェクトの一部は元々 **unlaxer-parser 2.x** に対してビルドされたものです。`UBNFAST`、`UBNFMapper`、`CodegenMain` エントリポイントの API 変更によってビルドが失敗する可能性があるため、アップグレード前に各プロジェクトの最終検証バージョンを確認してください。

| Downstream プロジェクト | 最終検証バージョン | ステータス |
|----------------------|----------------|----------|
| [tinyexpression](https://github.com/opaopa6969/tinyexpression) | CI はビルド中の版、過去の記録は 3.0.4 | [Downstream CI](.github/workflows/maven.yml) で固定 revision の Java downstream の `p4-smoke`・mapper・LSP を検証。Classic Rust の本番動作検証とは別 |
| [onigiri-parser](https://github.com/opaopa6969/onigiri-parser) | 3.0.1 | `mvn compile` 成功（[#27](https://github.com/opaopa6969/unlaxer-parser/issues/27)） |
| [fraud-alert](https://github.com/opaopa6969/fraud-alert) | 2.8.0 | 3.x 未検証 |

アップグレード前に、[2.x → 3.x 移行ガイド](./docs/migration-2.x-to-3.x-ja.md)と [CHANGELOG](./CHANGELOG.md) の `2.8.0 → 3.0.0` 破壊的変更セクションを確認してください。

---

## ドキュメント

[Java の構文診断ポリシー（DetailedOnFailure）](docs/java-diagnostics-policy.md)

| ドキュメント | 説明 | 言語 |
|------------|------|------|
| [図でわかる UBNF v2](./docs/ubnf-v2-illustrated-ja.md) | 宣言的 token から AST、grammar の部品化、capture と巻き戻しまで。検証済みの例付き | [JA](./docs/ubnf-v2-illustrated-ja.md) |
| [Getting Started](./docs/getting-started-ja.md) | Maven 設定、最初の文法、完全ウォークスルー | [EN](./docs/getting-started.md) / [JA](./docs/getting-started-ja.md) |
| [UBNF ガイド](./docs/ubnf-guide-ja.md) | UBNF 構文全体、全アノテーション、機能マトリックス | [EN](./docs/ubnf-guide.md) / [JA](./docs/ubnf-guide-ja.md) |
| [アーキテクチャ](./docs/architecture-ja.md) | Bootstrap パイプライン、コンビネータカタログ、ParserIR | [EN](./docs/architecture.md) / [JA](./docs/architecture-ja.md) |
| [パーサーの基礎](./unlaxer-common/docs/tutorial-parser-fundamentals-dialogue.ja.md) | コアとなるパーサーコンビネータの概念 | [EN](./unlaxer-common/docs/tutorial-parser-fundamentals-dialogue.en.md) / [JA](./unlaxer-common/docs/tutorial-parser-fundamentals-dialogue.ja.md) |
| [UBNF から LSP/DAP へのチュートリアル](./unlaxer-dsl/docs/tutorial-ubnf-to-lsp-dap-dialogue.ja.md) | 文法から IDE サポートまでの全パイプライン | [EN](./unlaxer-dsl/docs/tutorial-ubnf-to-lsp-dap-dialogue.en.md) / [JA](./unlaxer-dsl/docs/tutorial-ubnf-to-lsp-dap-dialogue.ja.md) |
| [クイックスタート（5分）](./unlaxer-dsl/docs/quickstart-dialogue.ja.md) | 対話形式の入門ガイド | [EN](./unlaxer-dsl/docs/quickstart-dialogue.en.md) / [JA](./unlaxer-dsl/docs/quickstart-dialogue.ja.md) |
| [LLM 時代と Unlaxer](./unlaxer-dsl/docs/llm-era-and-unlaxer-dialogue.ja.md) | LLM の時代にフレームワークが依然として重要な理由 | [EN](./unlaxer-dsl/docs/llm-era-and-unlaxer-dialogue.en.md) / [JA](./unlaxer-dsl/docs/llm-era-and-unlaxer-dialogue.ja.md) |

---

## なぜ unlaxer なのか？

| | ANTLR | tree-sitter | PEG.js | **unlaxer** |
|---|---|---|---|---|
| 言語 | Java, C#, Python, ... | C + バインディング | JavaScript | **Java / Rust** |
| パーサー種別 | ALL(*) | GLR | PEG | **PEG + コンビネータ** |
| AST 生成 | 手動 | 手動 | 手動 | **自動**（`@mapping` から） |
| エバリュエータスケルトン | なし | なし | なし | **あり** |
| LSP 生成 | なし | 部分的（クエリ） | なし | **あり** |
| DAP 生成 | なし | なし | なし | **あり** |
| 文法アノテーション | なし | なし | なし | **あり**（`@mapping`、`@leftAssoc`、`@eval` など） |
| 演算子の結合性 | 文法内 | 文法内 | 手動 | **`@leftAssoc` / `@rightAssoc`** |
| 依存関係ゼロ | なし | なし | なし | **あり** (unlaxer-common) |
| Bootstrap / 自己ホスティング | なし | あり | なし | **部分的**（Bootstrap 節を参照） |

unlaxer は、文法から実用的な IDE サポートまでを最小限のボイラープレートで実現したい Java / Rust チームのために設計されています。

---

## プロジェクト構成

```
unlaxer-parser/
  +-- unlaxer-common/     コアパーサーコンビネータライブラリ（依存関係ゼロ）
  |     +-- src/          コンビネータ ~50 個、エレメンタリーパーサー ~30 個
  |     +-- docs/         パーサーの基礎チュートリアル
  +-- unlaxer-dsl/        コードジェネレータ: UBNF -> Parsers + AST + Mapper + Evaluator + LSP + DAP
  |     +-- grammar/      ubnf.ubnf（UBNF 自身の文法定義）
  |     +-- src/          Bootstrap パーサー、codegen パイプライン、IR
  |     +-- docs/         UBNF チュートリアル、拡張ロードマップ、ParserIR 設計
  +-- rust/               Rust frontend, generator, runtime, LSP / DAP, examples
  +-- spec-corpus/        Shared Java / Rust fixtures
  +-- docs/               トップレベルガイド（アーキテクチャ、UBNF ガイド、入門）
```

- **[unlaxer-common](./unlaxer-common/)** — RELAX NG にインスパイアされたパーサーコンビネータ。無制限の先読み、バックトラッキング、包括的なロギング。純粋な Java、依存関係ゼロ。
- **[unlaxer-dsl](./unlaxer-dsl/)** — `.ubnf` 文法ファイルを読み込み、必要な Java コードをすべて生成します。

---

## foundation-poisonpills について

他の `org.unlaxer` 関連資料で `foundation-poisonpills` という名前を目にすることがあります。これはパーサーのモジュールでは**なく**、**unlaxer-parser はこれを一切参照していません**（本リポジトリにそのような依存・テスト・codegen フィクスチャは存在しません）。これは独立したリポジトリにある**別プロジェクト** `org.unlaxer:unlaxer-foundation-poisonpills-parent` で、パースやバックトラッキングとは無関係な、Java 向けの汎用**故障注入（fault injection）ツールキット**です。`Poisoned.trigger(...)` で注入点を設け、実行時に `ThrowPill`（例外を投げる）や `DelayPill`（遅延を注入する）などの「pill」を差し込んで、コードがどれだけ丁寧に失敗するかを検証します。その CHANGELOG には 2026-01-15 付の `1.0.0` リリースが記録されており、親 POM は現在 `1.2.0-SNAPSHOT` です。**unlaxer-parser のビルドや使用にこのモジュールは必要ありません**。

---

## ライセンス

MIT ライセンス。詳細は [LICENSE](./LICENSE) を参照してください。

## コントリビューション

コントリビューションを歓迎します。[GitHub](https://github.com/opaopa6969/unlaxer-parser) で Issue または Pull Request をお寄せください。

## 著者

[opaopa6969](https://github.com/opaopa6969)

---

## MCP サーバ

unlaxer-parser は [volta](https://github.com/opaopa6969/volta-mcp) ファサード（`https://mcp.unlaxer.org/mcp`）で namespace **`unlaxer`** として MCP サーバを提供しています。

### Tools

サーバは `unlaxer serve`（Rust。JVM も Node も使わない。Java の CLI も同じ要求に同じ応答を返す）。#1117（2026-12-17）で、
以前の Node のサーバ（`mcp/server.mjs`）と 7 つの tool は使わなくなり、repository から消した。詳しくは [docs/aot-and-services.md](docs/aot-and-services.md)。

| Tool | 説明 | 副作用 |
|------|------|--------|
| `unlaxer__check` | UBNF 文法から Java / Rust の parser を生成できるか（`unlaxer check` と同じ JSON） | なし |
| `unlaxer__forest` | 入力のすべての構文木（`unlaxer forest` と同じ JSON） | なし |
| `unlaxer__generate` | サーバの `--output-root` の直下に Rust の parser の module を書く（新しいディレクトリだけ。上書きしない） | 書く |

### Resources

- `skill://write_ubnf_grammar` — UBNF 文法の書き方
- `skill://build_dsl_with_unlaxer` — unlaxer で DSL を作る手順

### ローカル起動

```bash
cargo build --release --locked --manifest-path rust/Cargo.toml -p unlaxer-generator --bin unlaxer
mkdir -p /tmp/unlaxer-out
rust/target/release/unlaxer serve --http 9228 --output-root /tmp/unlaxer-out   # http://127.0.0.1:9228 と出る

# ヘルスチェック
curl http://127.0.0.1:9228/healthz
```

本番は `run.sh` が同じコマンドを起動する（`PORT`・`BIND`・`OUTPUT_ROOT`・`UNLAXER_BIN`、任意の `run.env`）。

### volta 参加状況

- Hostname: `unlaxer.unlaxer.org`
- Port: 9228
- Namespace: `unlaxer`
- Min role: MEMBER

設計の詳細は `docs/mcp/DESIGN.md`、デプロイ状況は `docs/mcp/STATUS.md` を参照してください。

## Classic と ubnfc の選び方

このリポジトリのコンビネータ実行系（**unlaxer Classic**）と、UBNF コンパイラ **ubnfc** のどちらを使うかの目安: [docs/engine-selection-guide-ja.md](docs/engine-selection-guide-ja.md)

## 型に基づく編集支援の API

3.3.0 には Java / Rust 共通の[型・scope・期待型モデル](docs/semantic-model.md)がある。UBNF から生成した AST を adapter で接続し、ユーザー定義型を合成して引数の型に適合する変数を補完できる。[実行例](examples/semantic-model/README.md)を参照。既存言語への型構文・LSP の自動追加を意味しない。

3.3.0 では [`@tokenStream: enabled`](docs/token-stream.md) により、生成した Java / Rust parser で文字列直接解析・trivia cache・遅延 token 化・事前 token 化を選択できる。原文の位置とコメントを保持し、既定は直接解析を維持する。

文字種境界は既存 token の合成で表せる。実行時辞書には Java / Rust 共通の immutable parse bindings を使う。
[仕様と実行例](docs/parse-composition.md)、[辞書 resolver の実行チュートリアル](examples/resolver-tutorial/README.md)を参照。
