[English](./getting-started.md) | [日本語](./getting-started-ja.md)

---

# Getting Started with unlaxer-parser

**Version**: 4.0.0

This guide walks you through building a complete calculator language with unlaxer-parser from scratch — Maven setup, grammar, code generation, and a working evaluator.

---

## Table of Contents

- [Prerequisites](#prerequisites)
- [Step 1: Create a Maven Project](#step-1-create-a-maven-project)
- [Step 2: Add Dependencies](#step-2-add-dependencies)
- [Step 3: Configure the Code Generator](#step-3-configure-the-code-generator)
- [Step 4: Write Your First Grammar](#step-4-write-your-first-grammar)
- [Step 5: Generate Code](#step-5-generate-code)
- [Step 6: Explore the Generated Code](#step-6-explore-the-generated-code)
- [Step 7: Write the Evaluator](#step-7-write-the-evaluator)
- [Step 8: Write a Test](#step-8-write-a-test)
- [Step 9: Add Variables](#step-9-add-variables)
- [Next Steps](#next-steps)

---

## Prerequisites

- Java 21 or later (on Java 17 use the `unlaxer-common-jdk17` / `unlaxer-dsl-jdk17` artifacts instead; see the README)
- Maven 3.8 or later
- Basic Java knowledge

---

## Step 1: Create a Maven Project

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

## Step 2: Add Dependencies

Edit `pom.xml` to require Java 21 and add unlaxer:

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

    <!-- for tests -->
    <dependency>
        <groupId>junit</groupId>
        <artifactId>junit</artifactId>
        <version>4.13.2</version>
        <scope>test</scope>
    </dependency>
</dependencies>
```

---

## Step 3: Configure the Code Generator

Add the `exec-maven-plugin` to run the unlaxer code generator during `generate-sources`:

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

## Step 4: Write Your First Grammar

Create `src/main/resources/tinycalc.ubnf`:

```ubnf
grammar TinyCalc {
  @package: com.example.tinycalc

  // Skip spaces, newlines and Java comments between tokens
  @whitespace: javaStyle

  // Tokens are read by Java parser classes
  token NUMBER = org.unlaxer.parser.elementary.NumberParser
  token EOF    = org.unlaxer.parser.elementary.EndOfSourceParser

  // The grammar starts here
  @root
  @mapping(Program, params=[expression])
  Program ::= Expression @expression EOF ;

  // Left-associative addition and subtraction
  @mapping(BinaryExpr, params=[left, op, right])
  @leftAssoc
  @precedence(level=1)
  Expression ::= Term @left { AddOp @op Term @right } ;

  // Left-associative multiplication and division
  @mapping(BinaryExpr, params=[left, op, right])
  @leftAssoc
  @precedence(level=2)
  Term ::= Factor @left { MulOp @op Factor @right } ;

  // Numbers and parentheses
  Factor ::= Literal | '(' Expression ')' ;

  // Capture the text. Capturing NUMBER itself would give an int field
  @mapping(NumberLiteral, params=[value])
  Literal ::= Digits @value ;
  Digits ::= NUMBER ;

  // Operators
  AddOp ::= '+' | '-' ;
  MulOp ::= '*' | '/' ;
}
```

### What this grammar says

- **`@root`**: parsing begins at `Program`
- **`@mapping(Program, params=[expression])`**: generate a record `Program` with the field `expression`, filled from the capture `@expression`
- **`@leftAssoc`**: `10-3-2` means `(10-3)-2`, not `10-(3-2)`. The rule must have the shape `left { op right }`
- **`@precedence(level=...)`**: required with `@leftAssoc`. The larger level binds tighter, so `*` comes before `+`
- **`@whitespace: javaStyle`**: spaces, newlines and Java comments between tokens are skipped

---

## Step 5: Generate Code

```bash
mvn generate-sources
```

If successful, you will find four generated files under `target/generated-sources/ubnf/com/example/tinycalc/`:

```
TinyCalcParsers.java    -- one parser class per grammar rule
TinyCalcAST.java        -- sealed interface + records for the AST
TinyCalcMapper.java     -- converts the raw parse tree to typed AST nodes
TinyCalcEvaluator.java  -- abstract visitor with one method per AST node type
```

---

## Step 6: Explore the Generated Code

### TinyCalcAST.java (excerpt)

```java
public sealed interface TinyCalcAST permits
    TinyCalcAST.Program, TinyCalcAST.BinaryExpr, TinyCalcAST.NumberLiteral {

    record Program(TinyCalcAST.BinaryExpr expression) implements TinyCalcAST {}

    record BinaryExpr(TinyCalcAST left, List<String> op, List<TinyCalcAST> right)
        implements TinyCalcAST {}

    record NumberLiteral(String value) implements TinyCalcAST {}
}
```

`op` and `right` are lists because the rule repeats: `10 - 3 - 2` is one `BinaryExpr` with the operand `10` in `left`, `op=[-, -]`, and the operands `3` and `2` in `right`. The order in the lists is the order in the source, so the evaluator applies them from left to right. An operand without an operator is also a `BinaryExpr`, with empty lists.

### TinyCalcEvaluator.java (excerpt)

```java
public abstract class TinyCalcEvaluator<T> {
    public T eval(TinyCalcAST node) {
        return switch (node) {
            case TinyCalcAST.Program n    -> evalProgram(n);
            case TinyCalcAST.BinaryExpr n -> evalBinaryExpr(n);
            // ... one case per AST node type
        };
    }

    protected abstract T evalProgram(TinyCalcAST.Program node);
    protected abstract T evalBinaryExpr(TinyCalcAST.BinaryExpr node);
    protected abstract T evalNumberLiteral(TinyCalcAST.NumberLiteral node);
}
```

---

## Step 7: Write the Evaluator

Create `src/main/java/com/example/tinycalc/CalcEvaluator.java`:

```java
package com.example.tinycalc;

public class CalcEvaluator extends TinyCalcEvaluator<Double> {

    @Override
    protected Double evalProgram(TinyCalcAST.Program node) {
        return eval(node.expression());
    }

    @Override
    protected Double evalBinaryExpr(TinyCalcAST.BinaryExpr node) {
        // Apply the operators from left to right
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

    // The captured text of the number
    @Override
    protected Double evalNumberLiteral(TinyCalcAST.NumberLiteral node) {
        return Double.parseDouble(node.value());
    }
}
```

---

## Step 8: Write a Test

Create `src/test/java/com/example/tinycalc/CalcTest.java`:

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
        // multiplication before addition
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

Run with:

```bash
mvn test
```

---

## Step 9: Add Variables

Replace `src/main/resources/tinycalc.ubnf` with this grammar. It adds `IDENTIFIER`, `VarDecl` and `VarRef`:

```ubnf
grammar TinyCalc {
  @package: com.example.tinycalc

  // Skip spaces, newlines and Java comments between tokens
  @whitespace: javaStyle

  // Tokens are read by Java parser classes
  token NUMBER     = org.unlaxer.parser.elementary.NumberParser
  token IDENTIFIER = org.unlaxer.parser.clang.IdentifierParser
  token EOF        = org.unlaxer.parser.elementary.EndOfSourceParser

  // Zero or more declarations, then the expression
  @root
  @mapping(Program, params=[variables, expression])
  Program ::= { VarDecl @variables } Expression @expression EOF ;

  // var x = 1 + 2;
  @mapping(VarDecl, params=[name, value])
  VarDecl ::= 'var' IDENTIFIER @name '=' Expression @value ';' ;

  // A name in an expression
  @mapping(VarRef, params=[name])
  VarRef ::= IDENTIFIER @name ;

  // Left-associative addition and subtraction
  @mapping(BinaryExpr, params=[left, op, right])
  @leftAssoc
  @precedence(level=1)
  Expression ::= Term @left { AddOp @op Term @right } ;

  // Left-associative multiplication and division
  @mapping(BinaryExpr, params=[left, op, right])
  @leftAssoc
  @precedence(level=2)
  Term ::= Factor @left { MulOp @op Factor @right } ;

  // Numbers and parentheses
  Factor ::= Literal | VarRef | '(' Expression ')' ;

  // Capture the text. Capturing NUMBER itself would give an int field
  @mapping(NumberLiteral, params=[value])
  Literal ::= Digits @value ;
  Digits ::= NUMBER ;

  // Operators
  AddOp ::= '+' | '-' ;
  MulOp ::= '*' | '/' ;
}
```

Then replace `CalcEvaluator.java`. `evalProgram` runs the declarations first, and the two new methods store and read the variables:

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
        // Apply the operators from left to right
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

    // The captured text of the number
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
            throw new IllegalArgumentException("Undefined variable: " + node.name());
        }
        return value;
    }
}
```

Now `var x = 1 + 2; x * 2` evaluates to `6.0`. The tests from Step 8 still pass.

---

## Next Steps

| What | Where |
|------|-------|
| Full UBNF syntax reference | [docs/ubnf-guide.md](./ubnf-guide.md) |
| Architecture deep-dive | [docs/architecture.md](./architecture.md) |
| LSP and DAP generation | [unlaxer-dsl/docs/tutorial-ubnf-to-lsp-dap-dialogue.en.md](../unlaxer-dsl/docs/tutorial-ubnf-to-lsp-dap-dialogue.en.md) |
| Real-world example | [tinyexpression](https://github.com/opaopa6969/tinyexpression) |
| Parser combinator concepts | [unlaxer-common/docs/tutorial-parser-fundamentals-dialogue.en.md](../unlaxer-common/docs/tutorial-parser-fundamentals-dialogue.en.md) |
