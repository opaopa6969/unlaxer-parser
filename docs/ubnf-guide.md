[English](./ubnf-guide.md) | [日本語](./ubnf-guide-ja.md)

---

# UBNF Language Guide

**Version**: 4.0.0

UBNF (Unlaxer BNF) is the grammar definition language for unlaxer-parser. It is a typed, annotation-driven extension of EBNF designed to express not just recognition semantics but also code generation intent.

---

## Table of Contents

- [Grammar File Structure](#grammar-file-structure)
- [Token Declarations](#token-declarations)
- [Rule Declarations](#rule-declarations)
- [Syntax Reference](#syntax-reference)
- [Annotations](#annotations)
- [Operator Associativity](#operator-associativity)
- [Whitespace and Comment Handling](#whitespace-and-comment-handling)
- [Grammar Import](#grammar-import)
- [Feature Matrix](#feature-matrix)
- [Complete Example: TinyCalc](#complete-example-tinycalc)

---

## Grammar File Structure

Within a grammar, declarations follow **imports → global settings → token and rule declarations**.
Token and rule declarations may be interleaved: a token may appear after a rule.
Each kind retains its declaration order. `token ::= 'a';` remains a rule named `token`.
This allows tokens to stay near the rules that use them ([decision, Japanese](token-declaration-order.md)).

A `.ubnf` file contains one or more `grammar` blocks:

```ubnf
grammar GrammarName {
  // Global settings
  @package: com.example.pkg
  @whitespace: javaStyle
  @comment: { line: '//' }

  // Token declarations
  token IDENTIFIER = org.unlaxer.parser.clang.IdentifierParser
  token NUMBER     = org.unlaxer.parser.elementary.NumberParser

  // Rule declarations
  @root
  Start ::= ... ;

  Rule ::= ... ;
}
```

A grammar block can `@import` rules from another grammar:

```ubnf
@import base from 'path/to/base.ubnf'
```

---

## Token Declarations

Tokens recognize character sequences. In format 2, `token NAME ::= expression ;` declares
the recognition itself and generates Java/Rust parsers without calling a host parser class.

```ubnf
grammar Numbers {
  @ubnf: v2
  @feature: declarativeTokensV1
  token DIGIT ::= CHAR_RANGE('0', '9');
  token INTEGER ::= ['+' | '-'] DIGIT+;
  @root @mapping(Value, params=[text]) Root ::= INTEGER @text;
}
```

No implicit trivia is inserted inside tokens. See [declarative tokens](declarative-tokens.md)
for expression lookahead, local raw capture/backreferences, strings and variable-length fences.
The `token NAME = ...` forms below remain available for compatibility.

### Simple token (class reference)

```ubnf
token IDENTIFIER = org.unlaxer.parser.clang.IdentifierParser
token NUMBER     = org.unlaxer.parser.elementary.NumberParser
```

The short form (unqualified class name) is allowed but produces a `W-TOKEN-UNRESOLVED` warning. Use fully qualified names to suppress warnings. When the short name matches a class in a bundled parser package (`org.unlaxer.parser.elementary`, `posix`, `clang`, `combinator`, `ascii`), the warning's hint lists the fully qualified candidates, e.g. `Did you mean 'org.unlaxer.parser.elementary.NumberParser'?`.

### UNTIL token

Matches any character sequence up to (but not including) a terminator string:

```ubnf
token CODE_BODY = UNTIL('```')
token LINE      = UNTIL('\n')
```

### NEGATION token

Matches any character that is *not* in the referenced parser's match set:

```ubnf
token NON_QUOTE = NEGATION(SingleQuotedParser)
```

### LOOKAHEAD token

Succeeds if the next input matches the referenced parser, but consumes nothing:

```ubnf
token BEFORE_SEMICOLON = LOOKAHEAD(SemicolonParser)
```

### NEGATIVE_LOOKAHEAD token

Succeeds if the next input does *not* match the referenced parser, and consumes nothing:

```ubnf
token NOT_KEYWORD = NEGATIVE_LOOKAHEAD(KeywordParser)
```

---

## Rule Declarations

Rules define the recursive grammar. Each rule ends with `;`.

```ubnf
RuleName ::= body ;
```

---

## Syntax Reference

### Sequence (implicit)

Elements written adjacently form a sequence:

```ubnf
Assignment ::= IDENTIFIER '=' Expression ;
```

### Alternation `|`

```ubnf
Literal ::= NUMBER | STRING | 'true' | 'false' ;
```

### Grouping `(...)`

```ubnf
Factor ::= '(' Expression ')' | NUMBER ;
```

### Zero or more `{...}` or `*`

```ubnf
Statements ::= { Statement } ;     // UBNF brace syntax
Words       ::= Word* ;            // postfix syntax
```

### One or more `+`

```ubnf
Digits ::= DIGIT+ ;
```

### Zero or one `[...]` or `?`

```ubnf
OptSign ::= [SignParser] ;         // bracket syntax
OptSign ::= SignParser? ;          // postfix syntax
```

### String literal `'...'`

```ubnf
Assign ::= IDENTIFIER '=' Expression ;
Plus   ::= '+' ;
```

Escape sequences inside literals: `\n`, `\t`, `\r`, `\\`, `\'`.

### Capture `@name`

Marks a parse-tree element for extraction by `@mapping`:

```ubnf
@mapping(BinaryExpr, params=[left, op, right])
BinaryExpr ::= Expression @left Operator @op Expression @right ;
```

### Comments

Line comments with `//`:

```ubnf
// This is a comment
Rule ::= A B ; // inline comment
```

---

## Annotations

Annotations appear directly before a rule declaration and control code generation behavior.

### `@root`

Marks the grammar entry point. Exactly one rule must be annotated `@root`.

```ubnf
@root
Program ::= { Statement } EOF ;
```

### `@mapping(TypeName, params=[field1, field2, ...])`

Generates a Java `record TypeName(FieldType field1, FieldType field2, ...)` and a corresponding `evalXxx` method in the evaluator skeleton. The `params` list must match capture names (`@name`) in the rule body.

```ubnf
@mapping(FunctionCall, params=[name, args])
FunctionCall ::= IDENTIFIER @name '(' ArgList @args ')' ;
```

Field types are inferred:
- `NumberParser` capture → `int`
- Rule reference capture → the mapped record type of that rule
- Token capture without type → `String` (the matched text)

### `@leftAssoc` / `@rightAssoc`

Controls operator associativity for binary expression rules. Without this annotation, repeated operator sequences are right-associative by default.

```ubnf
@mapping(BinaryExpr, params=[left, op, right])
@leftAssoc
Addition ::= Term @left { AddOp @op Term @right } ;

@mapping(Power, params=[base, exp])
@rightAssoc
Exponent ::= Factor @base '^' Factor @exp ;
```

### `@longestChoice`

Tries every top-level alternative and selects the successful alternative that consumes the most
input. Equal-length matches keep declaration order. Use it only where longest-match semantics are
required; ordinary alternation remains PEG-style first-success and is faster.

```ubnf
@longestChoice
RootExpression ::= NumberExpression | BooleanExpression | StringExpression ;
```

The annotation requires at least two alternatives and cannot be combined with `@leftAssoc` or
`@rightAssoc`. Custom parsers and listeners below this rule must not perform non-transactional
external side effects. See [the tuning note](performance-tuning-ja.md) for the rollback and cost model.

### `@predictiveChoice`

Preserves ordinary declaration-ordered choice while skipping alternatives whose leading literal
cannot match the current input. Alternatives with an unknown FIRST prefix always remain candidates,
and the ordinary full choice is retried if every predicted candidate fails. Acceptance and failure
diagnostics therefore remain compatible with ordinary `Choice`.

```ubnf
@predictiveChoice
RootExpression ::= 'number:' Number | 'string:' String | DynamicExpression ;
```

The annotation requires at least two alternatives and cannot be combined with `@leftAssoc`,
`@rightAssoc`, or `@longestChoice`. It is most useful on dispatch rules with distinct fixed prefixes;
nullable, recursive, and custom-parser prefixes conservatively remain unfiltered. See the
[tuning note](performance-tuning-ja.md) for the safety contract and cost model.

### `@whitespace: style`

Inserts implicit whitespace skipping between rule elements. Supported styles:

| Style | Behavior |
|-------|----------|
| `javaStyle` | Skips spaces, tabs, and newlines |
| `none` | No implicit whitespace skipping |

```ubnf
@whitespace: javaStyle
```

### `@comment: { line: '//' }`

Inserts implicit `//` line-comment skipping into rules that inherit the grammar default.
The only accepted form is one `@comment` setting whose block holds exactly `line: '//'`:

```ubnf
@comment: { line: '//' }
```

With `@whitespace: javaStyle` it adds nothing (javaStyle already skips line comments).
Without global whitespace (or with `none`) inheriting rules skip only `//` up to, not
including, CR / LF / EOF: line terminators, spaces and block comments stay significant, which
suits line-oriented grammars that match newlines explicitly. Rule-level `@whitespace(...)` and
`@interleave` keep their own policy. Other forms, duplicates and the combination with a named
global whitespace token are rejected with `E-COMMENT-SETTING` / `E-COMMENT-WHITESPACE`,
except next to `@whitespace: javaStyle`: there 3.3.0 generated them as javaStyle alone, so they
are still accepted, generate the same code and are reported as the warning `W-COMMENT-IGNORED`.
Java, Java-hosted Rust and native Rust generation behave the same; see
[the trivia contract](rule-trivia.md#global-comment712).

### `@enum`

Generates a Java `enum` from the alternatives of a rule. All alternatives must be string literals.

```ubnf
@enum
BoolLiteral ::= 'true' | 'false' ;
```

This produces:

```java
public enum BoolLiteral { TRUE, FALSE }
```

### `@commonField`

Lifts a field that appears in all `@mapping` variants of a sealed interface into a common interface method:

```ubnf
@commonField(name)
@mapping(FunctionCall, params=[name, args])
FunctionCall ::= IDENTIFIER @name '(' ArgList @args ')' ;

@commonField(name)
@mapping(VariableRef, params=[name])
VariableRef ::= IDENTIFIER @name ;
```

The generated sealed interface will have `String name();` as a default interface method.

### `@scopeTree(mode=lexical|dynamic)`

Marks a rule as a scope boundary. The code generator emits `enterScope` and `leaveScope` events in the ParserIR output.

```ubnf
@scopeTree(mode=lexical)
Block ::= '{' { Statement } '}' ;
```

### `@declares(symbol=capture)`

Marks a capture as a symbol definition within the current scope (used with `@scopeTree`). The `symbol=` argument names the capture that holds the declared name, and an optional `description=` string may follow:

```ubnf
@declares(symbol=name)
VarDecl ::= 'var' IDENTIFIER @name '=' Expression ;
```

### `@backref(name=capture)`

Marks a capture as a symbol use that must have been defined earlier in scope. The `name=` argument names the capture that holds the referenced name:

```ubnf
@backref(name=name)
VarRef ::= IDENTIFIER @name ;
```

### `@eval(key: 'value', ...)`

Attaches key/value evaluation metadata to a rule; consumed by the evaluator generator. Each entry is `identifier: 'string'`:

```ubnf
@eval(kind: 'binary')
Expression ::= Term @left { AddOp @op Term @right } ;
```

### `@precedence(level=N)`

Assigns an integer precedence level to a rule (used together with the associativity annotations for operator-precedence handling). `N` is an unsigned integer:

```ubnf
@precedence(level=2)
@leftAssoc
Term ::= Factor @left { MulOp @op Factor @right } ;
```

### `@interleave(profile=name)`

Marks a rule for interleaved parsing under the named profile (e.g. whitespace/comment interleaving policy). The `profile=` argument is an identifier:

```ubnf
@interleave(profile=default)
Document ::= { Element } ;
```

### `@doc('...')`

Attaches a documentation string to a rule; the generator carries it through to generated artifacts (e.g. hover text). Takes a single string literal:

```ubnf
@doc('A top-level statement.')
Statement ::= Assignment | Expression ;
```

### `@recovery(sync='...' | mode)`

Marks a rule for error recovery. Either give a sync-token string via `sync='...'`, or a bare recovery-mode identifier. The parser generator emits a recovery wrapper for the rule:

```ubnf
@recovery(sync=';')
Statement ::= Assignment ';' ;
```

For line-oriented languages, write `sync='\n'`. A `sync` whose entries are all blank (`''` or spaces) is rejected with `E-ANNOTATION-RECOVERY-SYNC`. See the [recovery contract](error-recovery.md) for CRLF and CR.

### `@catalog(context='...')`

Tags a rule with a catalog context string, consumed by the LSP generator to drive context-aware completion. Takes a single string literal:

```ubnf
@catalog(context='functions')
FunctionName ::= IDENTIFIER @name ;
```

### `@skip`

Marks a rule so that **no** AST record is generated for it and the mapper skips it (the rule participates in parsing but is elided from the AST). Takes no arguments:

```ubnf
@skip
Separator ::= ',' ;
```

### `@typeof(capture)` (element-level)

An element-level annotation written **inside** a rule body (not on the rule). It correlates the annotated element's type with the named capture:

```ubnf
Assignment ::= IDENTIFIER @name @typeof(value) '=' Expression @value ;
```

### Other names (`@name`)

Any other `@name` before a rule is a *Simple annotation*: it is kept as metadata (syntax tree, parser IR)
and no generator uses it. Only `@nestedCaptures` and `@autoCommit` have an effect. One interaction
remains: `@autoCommit` leaves a rule with such an annotation out of its analysis, so in a grammar that
uses `@autoCommit` the annotation can change where commits are inserted (the warning says so). Every other one is reported as the warning `W-ANNOTATION-IGNORED` at the annotation,
with the nearest known name when there is one (`@leftassoc` → `did you mean @leftAssoc?`), and
`--strict` / `--fail-on warning` turn it into a failure. A known name written with a space after `@`
(`@ leftAssoc`) or, for an annotation with arguments, without its `(` (`@mapping`) is such a Simple
annotation too. `@name(args)` with an unknown name is a syntax error. See
[Simple annotations](simple-annotations.md) (#715).

---

## Operator Associativity

For left-associative operators (most arithmetic), use `@leftAssoc` with the following pattern:

```ubnf
@mapping(BinaryExpr, params=[left, op, right])
@leftAssoc
Expression ::= Term @left { Operator @op Term @right } ;
```

The `{ Operator @op Term @right }` repetition combined with `@leftAssoc` causes the generator to build a left-folding loop rather than a right-recursive structure.

For right-associative operators (exponentiation, assignment):

```ubnf
@mapping(Power, params=[base, exp])
@rightAssoc
Power ::= Factor @base '^' Power @exp ;
```

---

## Whitespace and Comment Handling

When `@whitespace: javaStyle` is set globally, whitespace is skipped between every sequence element. You can override per-rule:

```ubnf
grammar MyGrammar {
  @whitespace: javaStyle

  // This rule gets javaStyle whitespace skipping
  Statement ::= KEYWORD Expression ';' ;

  // Override: no whitespace skipping inside this rule
  @whitespace(none)
  Digits ::= DIGIT+ ;
}
```

The items of `{ X }`, `X*`, `X+` and `X{n,m}` are separated the same way, whether X is a literal, a declared token or a group (token repeats: from the release after 4.0.0). When X references a rule, that rule's own setting applies.

A rule that builds a word or number by repeating a one-character token therefore also skips whitespace between the characters: without the override above, `Digits ::= DIGIT+ ;` reads `1 2`. To keep it atomic, put the repeat inside the token (`token DIGITS ::= CHAR_RANGE('0','9')+;`) or annotate the rule with `@whitespace(none)`. See the [rule trivia contract](rule-trivia.md#くり返しの要素の間1211).

---

## Grammar Import

Import rules from another grammar file using `@import`:

```ubnf
grammar ExtendedCalc {
  @import base from 'common/expressions.ubnf'

  @root
  Program ::= base.Expression EOF ;
}
```

The imported rules are available under the alias namespace.

---

## Feature Matrix

| Feature | Syntax | Status |
|---------|--------|--------|
| Sequence | implicit adjacency | Stable |
| Alternation | `\|` | Stable |
| Group | `(...)` | Stable |
| Zero or more | `{...}` / `*` | Stable |
| One or more | `+` | Stable (v2.8+) |
| Zero or one | `[...]` / `?` | Stable |
| String literal | `'...'` | Stable |
| Capture | `@name` | Stable |
| `@root` | annotation | Stable |
| `@mapping` | annotation | Stable |
| `@leftAssoc` / `@rightAssoc` | annotation | Stable |
| `@longestChoice` | annotation | Stable (v3.0.15+) |
| `@predictiveChoice` | annotation | Development |
| `@predicate('name')` | annotation | Development ([semantic predicates](semantic-predicates.md)) |
| `@whitespace` | global setting | Stable |
| `@comment` | global setting | Stable |
| `@literalBoundary: none` | global setting | Development (literals match without a word boundary; `none` is the only value, `word` is a ubnfc feature and is rejected here) |
| `@enum` | annotation | Stable (v3.0+) |
| `@commonField` | annotation | Stable (v3.0+) |
| `@scopeTree` | annotation | Stable (v2.8+) |
| `@declares(symbol=...)` | annotation | Stable (v2.8+) |
| `@backref(name=...)` | annotation | Stable (v2.8+) |
| `@eval` | annotation | Recognized (generator support) |
| `@precedence(level=...)` | annotation | Recognized (generator support) |
| `@interleave(profile=...)` | annotation | Recognized (generator support) |
| `@doc('...')` | annotation | Recognized (generator support) |
| `@recovery(...)` | annotation | Recognized (generator support) |
| `@catalog(context=...)` | annotation | Recognized (generator support) |
| `@skip` | annotation | Recognized (generator support) |
| `@typeof(...)` | element-level annotation | Recognized (generator support) |
| `UNTIL(...)` token | token form | Stable (v2.8+) |
| `NEGATION(...)` token | token form | Stable (v2.8+) |
| `LOOKAHEAD(...)` token | token form | Stable (v2.8+) |
| `NEGATIVE_LOOKAHEAD(...)` token | token form | Stable (v2.8+) |
| `@import` | grammar directive | Stable (v3.0+) |

---

## Complete Example: TinyCalc

```ubnf
grammar TinyCalc {
  @package: com.example.tinycalc
  @whitespace: javaStyle
  @comment: { line: '//' }

  token NUMBER     = org.unlaxer.parser.elementary.NumberParser
  token IDENTIFIER = org.unlaxer.parser.clang.IdentifierParser
  token EOF        = org.unlaxer.parser.elementary.EndOfSourceParser

  @root
  @mapping(Program, params=[expr])
  Program ::= Expression @expr EOF ;

  @mapping(BinaryExpr, params=[left, op, right])
  @leftAssoc
  Expression ::= Term @left { AddOp @op Term @right } ;

  @mapping(BinaryExpr, params=[left, op, right])
  @leftAssoc
  Term ::= Factor @left { MulOp @op Factor @right } ;

  Factor ::=
      NUMBER
    | IDENTIFIER
    | '(' Expression ')'
    | '-' Factor ;

  @enum
  AddOp ::= '+' | '-' ;

  @enum
  MulOp ::= '*' | '/' ;
}
```
