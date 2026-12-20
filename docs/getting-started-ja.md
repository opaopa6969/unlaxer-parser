[English](./getting-started.md) | [日本語](./getting-started-ja.md)

---

# unlaxer-parser 入門ガイド

**バージョン**: 4.0.0

このガイドでは、unlaxer-parser を使って完全な計算機言語をゼロから構築する手順を説明します — Maven の設定、文法の記述、コード生成、そして動作するエバリュエーターの実装まで。

---

## 目次

- [前提条件](#前提条件)
- [ステップ1: Maven プロジェクトの作成](#ステップ1-maven-プロジェクトの作成)
- [ステップ2: 依存関係の追加](#ステップ2-依存関係の追加)
- [ステップ3: コードジェネレーターの設定](#ステップ3-コードジェネレーターの設定)
- [ステップ4: 最初の文法を書く](#ステップ4-最初の文法を書く)
- [ステップ5: コードを生成する](#ステップ5-コードを生成する)
- [ステップ6: 生成されたコードを確認する](#ステップ6-生成されたコードを確認する)
- [ステップ7: エバリュエーターを書く](#ステップ7-エバリュエーターを書く)
- [ステップ8: テストを書く](#ステップ8-テストを書く)
- [ステップ9: 変数を追加する](#ステップ9-変数を追加する)
- [次のステップ](#次のステップ)

---

## 前提条件

- Java 21 以降（Java 17 では代わりに `unlaxer-common-jdk17` / `unlaxer-dsl-jdk17` を使う。README 参照）
- Maven 3.8 以降
- Java の基本知識

---

## ステップ1: Maven プロジェクトの作成

```bash
mvn archetype:generate \
  -DgroupId=com.example \
  -DartifactId=tinycalc \
  -DarchetypeArtifactId=maven-archetype-quickstart \
  -DarchetypeVersion=1.4 \
  -DinteractiveMode=false
cd tinycalc
```

---

## ステップ2: 依存関係の追加

`pom.xml` を編集して Java 21 を要求し、unlaxer を追加します：

```xml
<properties>
    <maven.compiler.source>21</maven.compiler.source>
    <maven.compiler.target>21</maven.compiler.target>
</properties>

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

    <!-- テスト用 -->
    <dependency>
        <groupId>junit</groupId>
        <artifactId>junit</artifactId>
        <version>4.13.2</version>
        <scope>test</scope>
    </dependency>
</dependencies>
```

---

## ステップ3: コードジェネレーターの設定

`generate-sources` フェーズ中に unlaxer コードジェネレーターを実行するため、`exec-maven-plugin` を追加します：

```xml
<build>
    <plugins>
        <plugin>
            <groupId>org.codehaus.mojo</groupId>
            <artifactId>exec-maven-plugin</artifactId>
            <version>3.1.0</version>
            <executions>
                <execution>
                    <id>generate-ubnf</id>
                    <phase>generate-sources</phase>
                    <goals><goal>java</goal></goals>
                    <configuration>
                        <mainClass>org.unlaxer.dsl.CodegenMain</mainClass>
                        <arguments>
                            <argument>--grammar</argument>
                            <argument>${project.basedir}/src/main/resources/tinycalc.ubnf</argument>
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
            <version>3.4.0</version>
            <executions>
                <execution>
                    <id>add-source</id>
                    <phase>generate-sources</phase>
                    <goals><goal>add-source</goal></goals>
                    <configuration>
                        <sources>
                            <source>${project.build.directory}/generated-sources/ubnf</source>
                        </sources>
                    </configuration>
                </execution>
            </executions>
        </plugin>
    </plugins>
</build>
```

---

## ステップ4: 最初の文法を書く

`src/main/resources/tinycalc.ubnf` を作成します：

```ubnf
grammar TinyCalc {
  @package: com.example.tinycalc

  // トークンの間の空白・改行・Java のコメントを読み飛ばす
  @whitespace: javaStyle

  // トークンは Java のパーサークラスが読む
  token NUMBER = org.unlaxer.parser.elementary.NumberParser
  token EOF    = org.unlaxer.parser.elementary.EndOfSourceParser

  // 文法はここから始まる
  @root
  @mapping(Program, params=[expression])
  Program ::= Expression @expression EOF ;

  // 左結合の加算・減算
  @mapping(BinaryExpr, params=[left, op, right])
  @leftAssoc
  @precedence(level=1)
  Expression ::= Term @left { AddOp @op Term @right } ;

  // 左結合の乗算・除算
  @mapping(BinaryExpr, params=[left, op, right])
  @leftAssoc
  @precedence(level=2)
  Term ::= Factor @left { MulOp @op Factor @right } ;

  // 数値と括弧
  Factor ::= Literal | '(' Expression ')' ;

  // 文字列として受け取る。NUMBER を直接 capture すると int の field になる
  @mapping(NumberLiteral, params=[value])
  Literal ::= Digits @value ;
  Digits ::= NUMBER ;

  // 演算子
  AddOp ::= '+' | '-' ;
  MulOp ::= '*' | '/' ;
}
```

### この文法が表すもの

- **`@root`**: パースは `Program` から始まる
- **`@mapping(Program, params=[expression])`**: レコード `Program` を生成する。field `expression` には capture `@expression` の値が入る
- **`@leftAssoc`**: `10-3-2` は `10-(3-2)` ではなく `(10-3)-2` を表す。規則は `left { op right }` の形で書く
- **`@precedence(level=...)`**: `@leftAssoc` には必ず付ける。数が大きいほど強く結合するので、`*` が `+` より先になる
- **`@whitespace: javaStyle`**: トークンの間の空白・改行・Java のコメントを読み飛ばす

---

## ステップ5: コードを生成する

```bash
mvn generate-sources
```

成功すると、`target/generated-sources/ubnf/com/example/tinycalc/` に4つの生成ファイルが作成されます：

```
TinyCalcParsers.java    -- 文法ルールごとに1つのパーサークラス
TinyCalcAST.java        -- AST の sealed interface + レコード
TinyCalcMapper.java     -- 生のパースツリーを型付き AST ノードに変換
TinyCalcEvaluator.java  -- AST ノード型ごとに1つのメソッドを持つ抽象ビジター
```

---

## ステップ6: 生成されたコードを確認する

### TinyCalcAST.java（抜粋）

```java
public sealed interface TinyCalcAST permits
    TinyCalcAST.Program, TinyCalcAST.BinaryExpr, TinyCalcAST.NumberLiteral {

    record Program(TinyCalcAST.BinaryExpr expression) implements TinyCalcAST {}

    record BinaryExpr(TinyCalcAST left, List<String> op, List<TinyCalcAST> right)
        implements TinyCalcAST {}

    record NumberLiteral(String value) implements TinyCalcAST {}
}
```

規則が反復なので、`op` と `right` はリストになります。`10 - 3 - 2` は 1 つの `BinaryExpr` で、`left` に `10`、`op` に `[-, -]`、`right` に `3` と `2` が入ります。リストの順は原文の順なので、エバリュエータは左から順に計算します。演算子のない値も `BinaryExpr` になり、リストは空です。

### TinyCalcEvaluator.java（抜粋）

```java
public abstract class TinyCalcEvaluator<T> {
    public T eval(TinyCalcAST node) {
        return switch (node) {
            case TinyCalcAST.Program n    -> evalProgram(n);
            case TinyCalcAST.BinaryExpr n -> evalBinaryExpr(n);
            // ... AST ノード型ごとに1ケース
        };
    }

    protected abstract T evalProgram(TinyCalcAST.Program node);
    protected abstract T evalBinaryExpr(TinyCalcAST.BinaryExpr node);
    protected abstract T evalNumberLiteral(TinyCalcAST.NumberLiteral node);
}
```

---

## ステップ7: エバリュエーターを書く

`src/main/java/com/example/tinycalc/CalcEvaluator.java` を作成します：

```java
package com.example.tinycalc;

public class CalcEvaluator extends TinyCalcEvaluator<Double> {

    @Override
    protected Double evalProgram(TinyCalcAST.Program node) {
        return eval(node.expression());
    }

    @Override
    protected Double evalBinaryExpr(TinyCalcAST.BinaryExpr node) {
        // 演算子を左から順に適用する
        double result = eval(node.left());
        for (int i = 0; i < node.op().size(); i++) {
            double right = eval(node.right().get(i));
            result = switch (node.op().get(i).strip()) {
                case "+" -> result + right;
                case "-" -> result - right;
                case "*" -> result * right;
                case "/" -> result / right;
                default  -> throw new IllegalArgumentException("Unknown op: " + node.op().get(i));
            };
        }
        return result;
    }

    // capture した数値の文字列
    @Override
    protected Double evalNumberLiteral(TinyCalcAST.NumberLiteral node) {
        return Double.parseDouble(node.value());
    }
}
```

---

## ステップ8: テストを書く

`src/test/java/com/example/tinycalc/CalcTest.java` を作成します：

```java
package com.example.tinycalc;

import org.junit.Test;
import static org.junit.Assert.*;

public class CalcTest {

    private double calc(String input) {
        var ast = TinyCalcMapper.parse(input);
        return new CalcEvaluator().eval(ast);
    }

    @Test
    public void testAddition() {
        assertEquals(3.0, calc("1 + 2"), 0.001);
    }

    @Test
    public void testPrecedence() {
        // 乗算が加算より先
        assertEquals(7.0, calc("1 + 2 * 3"), 0.001);
    }

    @Test
    public void testParentheses() {
        assertEquals(9.0, calc("(1 + 2) * 3"), 0.001);
    }

    @Test
    public void testLeftAssociativity() {
        // 10 - 3 - 2 = (10 - 3) - 2 = 5
        assertEquals(5.0, calc("10 - 3 - 2"), 0.001);
    }
}
```

以下で実行します：

```bash
mvn test
```

---

## ステップ9: 変数を追加する

`src/main/resources/tinycalc.ubnf` を次の文法に置き換えます。`IDENTIFIER`・`VarDecl`・`VarRef` が増えています：

```ubnf
grammar TinyCalc {
  @package: com.example.tinycalc

  // トークンの間の空白・改行・Java のコメントを読み飛ばす
  @whitespace: javaStyle

  // トークンは Java のパーサークラスが読む
  token NUMBER     = org.unlaxer.parser.elementary.NumberParser
  token IDENTIFIER = org.unlaxer.parser.clang.IdentifierParser
  token EOF        = org.unlaxer.parser.elementary.EndOfSourceParser

  // 0 個以上の宣言のあとに式
  @root
  @mapping(Program, params=[variables, expression])
  Program ::= { VarDecl @variables } Expression @expression EOF ;

  // var x = 1 + 2;
  @mapping(VarDecl, params=[name, value])
  VarDecl ::= 'var' IDENTIFIER @name '=' Expression @value ';' ;

  // 式の中の名前
  @mapping(VarRef, params=[name])
  VarRef ::= IDENTIFIER @name ;

  // 左結合の加算・減算
  @mapping(BinaryExpr, params=[left, op, right])
  @leftAssoc
  @precedence(level=1)
  Expression ::= Term @left { AddOp @op Term @right } ;

  // 左結合の乗算・除算
  @mapping(BinaryExpr, params=[left, op, right])
  @leftAssoc
  @precedence(level=2)
  Term ::= Factor @left { MulOp @op Factor @right } ;

  // 数値と括弧
  Factor ::= Literal | VarRef | '(' Expression ')' ;

  // 文字列として受け取る。NUMBER を直接 capture すると int の field になる
  @mapping(NumberLiteral, params=[value])
  Literal ::= Digits @value ;
  Digits ::= NUMBER ;

  // 演算子
  AddOp ::= '+' | '-' ;
  MulOp ::= '*' | '/' ;
}
```

次に `CalcEvaluator.java` を置き換えます。`evalProgram` は先に宣言を実行し、増えた 2 つのメソッドが変数を書き込み・読み出しします：

```java
package com.example.tinycalc;

import java.util.HashMap;
import java.util.Map;

public class CalcEvaluator extends TinyCalcEvaluator<Double> {

    private final Map<String, Double> variables = new HashMap<>();

    @Override
    protected Double evalProgram(TinyCalcAST.Program node) {
        node.variables().forEach(this::eval);
        return eval(node.expression());
    }

    @Override
    protected Double evalBinaryExpr(TinyCalcAST.BinaryExpr node) {
        // 演算子を左から順に適用する
        double result = eval(node.left());
        for (int i = 0; i < node.op().size(); i++) {
            double right = eval(node.right().get(i));
            result = switch (node.op().get(i).strip()) {
                case "+" -> result + right;
                case "-" -> result - right;
                case "*" -> result * right;
                case "/" -> result / right;
                default  -> throw new IllegalArgumentException("Unknown op: " + node.op().get(i));
            };
        }
        return result;
    }

    // capture した数値の文字列
    @Override
    protected Double evalNumberLiteral(TinyCalcAST.NumberLiteral node) {
        return Double.parseDouble(node.value());
    }

    @Override
    protected Double evalVarDecl(TinyCalcAST.VarDecl node) {
        double value = eval(node.value());
        variables.put(node.name(), value);
        return value;
    }

    @Override
    protected Double evalVarRef(TinyCalcAST.VarRef node) {
        Double value = variables.get(node.name());
        if (value == null) {
            throw new IllegalArgumentException("未定義の変数: " + node.name());
        }
        return value;
    }
}
```

これで `var x = 1 + 2; x * 2` の値は `6.0` になります。ステップ8 のテストもそのまま通ります。

---

## 次のステップ

| 内容 | 場所 |
|------|------|
| UBNF 構文リファレンス全体 | [docs/ubnf-guide-ja.md](./ubnf-guide-ja.md) |
| アーキテクチャ詳細 | [docs/architecture-ja.md](./architecture-ja.md) |
| LSP と DAP の生成 | [unlaxer-dsl/docs/tutorial-ubnf-to-lsp-dap-dialogue.ja.md](../unlaxer-dsl/docs/tutorial-ubnf-to-lsp-dap-dialogue.ja.md) |
| 実世界の例 | [tinyexpression](https://github.com/opaopa6969/tinyexpression) |
| パーサーコンビネータの概念 | [unlaxer-common/docs/tutorial-parser-fundamentals-dialogue.ja.md](../unlaxer-common/docs/tutorial-parser-fundamentals-dialogue.ja.md) |
