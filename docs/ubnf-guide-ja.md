[English](./ubnf-guide.md) | [日本語](./ubnf-guide-ja.md)

---

# UBNF 言語ガイド

**バージョン**: 4.0.0

UBNF（Unlaxer BNF）は unlaxer-parser の文法定義言語です。認識セマンティクスだけでなく、コード生成の意図も表現するために設計された、型付きでアノテーション駆動の EBNF 拡張です。

新しい宣言的 token を学ぶ入口は [図でわかる UBNF v2](ubnf-v2-illustrated-ja.md) です。
本ガイドには旧形式の例も含まれます。v2 の認識仕様と部品化は図解入門と [宣言的 token の仕様](declarative-tokens.md) を参照してください。

---

## 目次

- [文法ファイル構造](#文法ファイル構造)
- [トークン宣言](#トークン宣言)
- [ルール宣言](#ルール宣言)
- [構文リファレンス](#構文リファレンス)
- [アノテーション](#アノテーション)
- [演算子の結合性](#演算子の結合性)
- [空白とコメントの処理](#空白とコメントの処理)
- [文法インポート](#文法インポート)
- [機能マトリックス](#機能マトリックス)
- [完全な例: TinyCalc](#完全な例-tinycalc)

---

## 文法ファイル構造

grammar 内は **import → グローバル設定 → token 宣言・規則宣言** の順に置きます。
token 宣言と規則宣言は交互に置いてよく、規則のあとにも token を宣言できます。
各種類の宣言順は保たれます。`token ::= 'a';` は名前が `token` の規則です。
規則の近くに token をまとめられるよう、この形を採用しています（[方針](token-declaration-order.md)）。

`.ubnf` ファイルは1つ以上の `grammar` ブロックを含みます：

```ubnf
grammar GrammarName {
  // グローバル設定
  @package: com.example.pkg
  @whitespace: javaStyle
  @comment: { line: '//' }

  // トークン宣言
  token IDENTIFIER = org.unlaxer.parser.clang.IdentifierParser
  token NUMBER     = org.unlaxer.parser.elementary.NumberParser

  // ルール宣言
  @root
  Start ::= ... ;

  Rule ::= ... ;
}
```

文法ブロックは別の文法からルールを `@import` できます：

```ubnf
@import base from 'path/to/base.ubnf'
```

---

## トークン宣言

トークンは文字シーケンスを認識するリーフパーサーです。format 2 では認識仕様そのものを
`token NAME ::= expression ;` と宣言し、Java/Rust の parser を生成できます。

```ubnf
grammar Numbers {
  @ubnf: v2
  @feature: declarativeTokensV1
  token DIGIT ::= CHAR_RANGE('0', '9');
  token INTEGER ::= ['+' | '-'] DIGIT+;
  @root @mapping(Value, params=[text]) Root ::= INTEGER @text;
}
```

token 内に空白は自動挿入されません。式への先読みと局所 raw capture / 再照合を含む
仕様・STRING・可変長 fence の例は [宣言的 token](declarative-tokens.md) を参照してください。
以下の `token NAME = ...` は既存文法の互換形式です。

### シンプルトークン（クラス参照）

```ubnf
token IDENTIFIER = org.unlaxer.parser.clang.IdentifierParser
token NUMBER     = org.unlaxer.parser.elementary.NumberParser
```

短縮形（非修飾クラス名）も使用できますが、`W-TOKEN-UNRESOLVED` 警告が発生します。警告を抑制するには完全修飾名を使用してください。短縮名が同梱パーサーパッケージ（`org.unlaxer.parser.elementary`, `posix`, `clang`, `combinator`, `ascii`）のクラスに一致する場合、警告の hint に完全修飾名の候補が列挙されます（例: `Did you mean 'org.unlaxer.parser.elementary.NumberParser'?`）。

### UNTIL トークン

ターミネーター文字列まで（ただし含まない）の任意の文字シーケンスにマッチします：

```ubnf
token CODE_BODY = UNTIL('```')
token LINE      = UNTIL('\n')
```

### NEGATION トークン

参照されたパーサーのマッチセットに*含まれない*任意の文字にマッチします：

```ubnf
token NON_QUOTE = NEGATION(SingleQuotedParser)
```

### LOOKAHEAD トークン

次の入力が参照されたパーサーにマッチする場合に成功しますが、何も消費しません：

```ubnf
token BEFORE_SEMICOLON = LOOKAHEAD(SemicolonParser)
```

### NEGATIVE_LOOKAHEAD トークン

次の入力が参照されたパーサーにマッチ*しない*場合に成功し、何も消費しません：

```ubnf
token NOT_KEYWORD = NEGATIVE_LOOKAHEAD(KeywordParser)
```

---

## ルール宣言

ルールは再帰的な文法を定義します。各ルールは `;` で終わります。

```ubnf
RuleName ::= body ;
```

---

## 構文リファレンス

### シーケンス（暗黙的）

隣接して記述された要素はシーケンスを形成します：

```ubnf
Assignment ::= IDENTIFIER '=' Expression ;
```

### 選択肢 `|`

```ubnf
Literal ::= NUMBER | STRING | 'true' | 'false' ;
```

### グループ `(...)`

```ubnf
Factor ::= '(' Expression ')' | NUMBER ;
```

### ゼロ以上 `{...}` または `*`

```ubnf
Statements ::= { Statement } ;     // UBNF 波括弧構文
Words       ::= Word* ;            // 後置構文
```

### 1回以上 `+`

```ubnf
Digits ::= DIGIT+ ;
```

### ゼロまたは1回 `[...]` または `?`

```ubnf
OptSign ::= [SignParser] ;         // 括弧構文
OptSign ::= SignParser? ;          // 後置構文
```

### 文字列リテラル `'...'`

```ubnf
Assign ::= IDENTIFIER '=' Expression ;
Plus   ::= '+' ;
```

リテラル内のエスケープシーケンス: `\n`、`\t`、`\r`、`\\`、`\'`。

### キャプチャ `@name`

`@mapping` が取り出すためのパースツリー要素をマークします：

```ubnf
@mapping(BinaryExpr, params=[left, op, right])
BinaryExpr ::= Expression @left Operator @op Expression @right ;
```

### コメント

`//` を使ったラインコメント：

```ubnf
// これはコメントです
Rule ::= A B ; // インラインコメント
```

---

## アノテーション

アノテーションはルール宣言の直前に記述され、コード生成の動作を制御します。

### `@root`

文法のエントリポイントをマークします。ちょうど1つのルールに `@root` が必要です。

```ubnf
@root
Program ::= { Statement } EOF ;
```

### `@mapping(TypeName, params=[field1, field2, ...])`

Java レコード `TypeName(FieldType field1, FieldType field2, ...)` と、エバリュエータスケルトン内の対応する `evalXxx` メソッドを生成します。`params` リストはルールボディのキャプチャ名（`@name`）と一致する必要があります。

```ubnf
@mapping(FunctionCall, params=[name, args])
FunctionCall ::= IDENTIFIER @name '(' ArgList @args ')' ;
```

フィールド型の推論：
- `NumberParser` キャプチャ → `int`
- ルール参照キャプチャ → そのルールのマッピングされたレコード型
- 型なしのトークンキャプチャ → `String`（マッチしたテキスト）

### `@leftAssoc` / `@rightAssoc`

二項式ルールの演算子の結合性を制御します。このアノテーションがない場合、繰り返し演算子シーケンスはデフォルトで右結合になります。

```ubnf
@mapping(BinaryExpr, params=[left, op, right])
@leftAssoc
Addition ::= Term @left { AddOp @op Term @right } ;

@mapping(Power, params=[base, exp])
@rightAssoc
Exponent ::= Factor @base '^' Factor @exp ;
```

### `@longestChoice`

トップレベルの全代替を試し、最も多く入力を消費した成功候補を選びます。同じ長さなら宣言順を
維持します。最長一致が必要な場所だけに指定してください。通常の選択は PEG 型の first-success
のままで、より低コストです。

```ubnf
@longestChoice
RootExpression ::= NumberExpression | BooleanExpression | StringExpression ;
```

2つ以上の代替が必要で、`@leftAssoc` / `@rightAssoc` とは併用できません。このルール配下の
custom parser と listener は、transaction 管理外の外部副作用を起こしてはいけません。
rollback とコストモデルは[チューニング実践ノート](performance-tuning-ja.md)を参照してください。

### `@predictiveChoice`

通常の宣言順選択を維持したまま、先頭 literal と一致し得ない代替を parse 前に除外します。
FIRST prefix を安全に求められない代替は常に候補へ残り、予測候補がすべて失敗した場合は通常の
選択を再実行するため、受理範囲と失敗診断は通常の `Choice` と同じです。

```ubnf
@predictiveChoice
RootExpression ::= 'number:' Number | 'string:' String | DynamicExpression ;
```

2つ以上の代替が必要で、`@leftAssoc` / `@rightAssoc` / `@longestChoice` とは併用できません。
固定 prefix の異なる dispatch rule で効果が高く、nullable・再帰・custom parser など解析不能な
prefix は最適化されません。詳細は[チューニング実践ノート](performance-tuning-ja.md)を参照してください。

### `@whitespace: style`

ルール要素間に暗黙の空白スキップを挿入します。サポートされているスタイル：

| スタイル | 動作 |
|---------|------|
| `javaStyle` | スペース、タブ、改行をスキップ |
| `none` | 暗黙の空白スキップなし |

```ubnf
@whitespace: javaStyle
```

### `@comment: { line: '//' }`

grammar 既定を継承する rule に `//` 行コメントの暗黙スキップを挿入します。受け付ける形は
`@comment` 1 個で、ブロックの中身がちょうど `line: '//'` のものだけです：

```ubnf
@comment: { line: '//' }
```

`@whitespace: javaStyle` と併記した場合は追加効果がありません（javaStyle は行コメントを含む）。
global whitespace が無い（または `none`）場合、継承 rule は `//` から CR / LF / EOF の直前までだけを
読み飛ばします。改行・空白・block comment は有意なままなので、改行を明示的に書く行指向の文法に
向きます。rule の `@whitespace(...)` と `@interleave` はそれぞれの設定を使います。その他の形、
重複、名前付き global whitespace との併記は `E-COMMENT-SETTING` / `E-COMMENT-WHITESPACE` で
拒否します。ただし `@whitespace: javaStyle` と併記した場合は、3.3.0 が javaStyle 単独と同じに
生成していたため拒否せず、同じ生成物のまま警告 `W-COMMENT-IGNORED` を出します。Java・Java-host Rust・native Rust の生成物は同じ動作です。詳細は
[trivia 契約](rule-trivia.md#global-comment712)。

### `@enum`

ルールの選択肢から Java `enum` を生成します。すべての選択肢は文字列リテラルである必要があります。

```ubnf
@enum
BoolLiteral ::= 'true' | 'false' ;
```

これにより以下が生成されます：

```java
public enum BoolLiteral { TRUE, FALSE }
```

### `@commonField`

sealed interface のすべての `@mapping` バリアントに共通して現れるフィールドを、共通のインターフェースメソッドに引き上げます：

```ubnf
@commonField(name)
@mapping(FunctionCall, params=[name, args])
FunctionCall ::= IDENTIFIER @name '(' ArgList @args ')' ;

@commonField(name)
@mapping(VariableRef, params=[name])
VariableRef ::= IDENTIFIER @name ;
```

生成された sealed interface は `String name();` をデフォルトインターフェースメソッドとして持ちます。

### `@scopeTree(mode=lexical|dynamic)`

ルールをスコープ境界としてマークします。コードジェネレーターは ParserIR 出力に `enterScope` および `leaveScope` イベントを出力します。

```ubnf
@scopeTree(mode=lexical)
Block ::= '{' { Statement } '}' ;
```

### `@declares(symbol=capture)`

キャプチャを現在のスコープ内のシンボル定義としてマークします（`@scopeTree` と組み合わせて使用）。`symbol=` 引数で、宣言される名前を保持するキャプチャを指定します。任意で `description=` 文字列を続けられます：

```ubnf
@declares(symbol=name)
VarDecl ::= 'var' IDENTIFIER @name '=' Expression ;
```

### `@backref(name=capture)`

キャプチャを、スコープ内で以前に定義されていなければならないシンボル使用としてマークします。`name=` 引数で、参照される名前を保持するキャプチャを指定します：

```ubnf
@backref(name=name)
VarRef ::= IDENTIFIER @name ;
```

### `@eval(key: 'value', ...)`

ルールに key/value の評価メタデータを付与します。エバリュエータジェネレータが消費します。各エントリは `識別子: '文字列'` の形です：

```ubnf
@eval(kind: 'binary')
Expression ::= Term @left { AddOp @op Term @right } ;
```

### `@precedence(level=N)`

ルールに整数の優先順位レベルを割り当てます（演算子優先順位の処理で結合性アノテーションと併用）。`N` は符号なし整数です：

```ubnf
@precedence(level=2)
@leftAssoc
Term ::= Factor @left { MulOp @op Factor @right } ;
```

### `@interleave(profile=name)`

ルールを、指定プロファイルによるインターリーブ解析の対象としてマークします（空白／コメントのインターリーブ方針など）。`profile=` 引数は識別子です：

```ubnf
@interleave(profile=default)
Document ::= { Element } ;
```

### `@doc('...')`

ルールにドキュメント文字列を付与します。ジェネレータはこれを生成物（ホバーテキストなど）へ引き継ぎます。文字列リテラルを1つ取ります：

```ubnf
@doc('トップレベルの文。')
Statement ::= Assignment | Expression ;
```

### `@recovery(sync='...' | mode)`

ルールをエラー回復の対象としてマークします。`sync='...'` で同期トークン文字列を与えるか、回復モードの識別子を裸で与えます。パーサージェネレータがそのルールに回復ラッパーを生成します：

```ubnf
@recovery(sync=';')
Statement ::= Assignment ';' ;
```

改行で区切る言語では`sync='\n'`と書きます。値がすべて空の`sync`（`''`や空白だけ）は
`E-ANNOTATION-RECOVERY-SYNC`で拒否します。

Java/Rustの生成rootとrule参照の両方に適用します。回復した領域はCP span/message付きCSTとして
残り、通常のtyped mapperは回復構文を拒否します。`auto`の後続候補、`skip`の前進規則、
状態rollback、Java旧版からの変更は[回復の契約](error-recovery.md)を参照してください。

### `@catalog(context='...')`

ルールにカタログコンテキスト文字列を付与します。LSP ジェネレータがコンテキスト対応補完の駆動に消費します。文字列リテラルを1つ取ります：

```ubnf
@catalog(context='functions')
FunctionName ::= IDENTIFIER @name ;
```

### `@skip`

ルールに AST レコードを**生成させず**、マッパーがそれをスキップするようにマークします（そのルールはパースには参加しますが AST からは除外されます）。引数はありません：

```ubnf
@skip
Separator ::= ',' ;
```

### `@typeof(capture)`（要素レベル）

ルール本体の**中**に記述する要素レベルのアノテーションです（ルールに付けるものではありません）。注釈された要素の型を、指定キャプチャと相関させます：

```ubnf
Assignment ::= IDENTIFIER @name @typeof(value) '=' Expression @value ;
```

### その他の名前（`@name`）

ルールの前のその他の `@name` は *Simple annotation* です。metadata（構文木・parser IR）として残り、
どの生成器もその名前を使いません。生成に作用するのは `@nestedCaptures` と `@autoCommit` だけです。
ただし `@autoCommit` は、この注釈を持つ rule を解析対象から外すので、`@autoCommit` を使う文法では
COMMIT の挿入位置が変わり得ます（警告文がそれを示します）。
それ以外は注釈の位置で警告 `W-ANNOTATION-IGNORED` を出し、近い既知名があれば候補を示します
（`@leftassoc` → `did you mean @leftAssoc?`）。`--strict` / `--fail-on warning` では失敗します。
既知名でも、`@` の後に空白を入れた形（`@ leftAssoc`）や、引数が必要な annotation を `(` なしで書いた形
（`@mapping`）は Simple annotation です。未知名に引数を付けた `@name(args)` は構文エラーです。
[Simple annotation](simple-annotations.md) を参照してください（#715）。

---

## 演算子の結合性

左結合演算子（ほとんどの算術演算）には、以下のパターンで `@leftAssoc` を使用します：

```ubnf
@mapping(BinaryExpr, params=[left, op, right])
@leftAssoc
Expression ::= Term @left { Operator @op Term @right } ;
```

`{ Operator @op Term @right }` の繰り返しと `@leftAssoc` の組み合わせにより、ジェネレーターは右再帰構造ではなく左折りたたみループを構築します。

右結合演算子（べき乗、代入）には：

```ubnf
@mapping(Power, params=[base, exp])
@rightAssoc
Power ::= Factor @base '^' Power @exp ;
```

---

## 空白とコメントの処理

`@whitespace: javaStyle` がグローバルに設定されている場合、すべてのシーケンス要素間で空白がスキップされます。

```ubnf
grammar MyGrammar {
  @whitespace: javaStyle

  // このルールは javaStyle の空白スキップを受ける
  Statement ::= KEYWORD Expression ';' ;
}
```

`{ X }`・`X*`・`X+`・`X{n,m}` の要素の間も同じで、X がリテラルでも、宣言した token でも、グループでもスキップされます（token のくり返しは 4.0.0 の次の版から）。X がルールの参照なら、参照先のルールの設定に従います。

1 文字の token をくり返して語や数を作ると、文字の間の空白もスキップされます。`Digits ::= DIGIT+ ;` は `1 2` も読みます。空白を許さないときは、くり返しを token の中に書くか、そのルールに `@whitespace(none)` を付けます。

```ubnf
token DIGITS ::= CHAR_RANGE('0','9')+;       // token の中は空白をスキップしない

@whitespace(none)
Digits ::= DIGIT+ ;                          // このルールだけスキップしない
```

詳しくは [ルール単位の空白の契約](rule-trivia.md#くり返しの要素の間1211) を参照してください。

---

## 文法インポート

`@import` を使って別の文法ファイルからルールをインポートします：

```ubnf
grammar ExtendedCalc {
  @import base from 'common/expressions.ubnf'

  @root
  Program ::= base.Expression EOF ;
}
```

インポートされたルールはエイリアス名前空間で使用できます。

---

## 機能マトリックス

| 機能 | 構文 | ステータス |
|-----|------|----------|
| シーケンス | 暗黙の隣接 | 安定 |
| 選択肢 | `\|` | 安定 |
| グループ | `(...)` | 安定 |
| ゼロ以上 | `{...}` / `*` | 安定 |
| 1回以上 | `+` | 安定 (v2.8+) |
| ゼロまたは1回 | `[...]` / `?` | 安定 |
| 文字列リテラル | `'...'` | 安定 |
| キャプチャ | `@name` | 安定 |
| `@root` | アノテーション | 安定 |
| `@mapping` | アノテーション | 安定 |
| `@leftAssoc` / `@rightAssoc` | アノテーション | 安定 |
| `@longestChoice` | アノテーション | 安定 (v3.0.15+) |
| `@predictiveChoice` | アノテーション | 4.0.0 |
| `@predicate('name')` | アノテーション | 4.0.0（[semantic predicate](semantic-predicates.md)） |
| `@whitespace` | グローバル設定 | 安定 |
| `@comment` | グローバル設定 | 安定 |
| `@literalBoundary: none` | グローバル設定 | 4.0.0（リテラルは語の境界を見ずに照合する。値は `none` だけ。`word` は ubnfc の機能で、ここでは拒否する） |
| `@enum` | アノテーション | 安定 (v3.0+) |
| `@commonField` | アノテーション | 安定 (v3.0+) |
| `@scopeTree` | アノテーション | 安定 (v2.8+) |
| `@declares(symbol=...)` | アノテーション | 安定 (v2.8+) |
| `@backref(name=...)` | アノテーション | 安定 (v2.8+) |
| `@eval` | アノテーション | 認識（ジェネレータ対応あり） |
| `@precedence(level=...)` | アノテーション | 認識（ジェネレータ対応あり） |
| `@interleave(profile=...)` | アノテーション | 認識（ジェネレータ対応あり） |
| `@doc('...')` | アノテーション | 認識（ジェネレータ対応あり） |
| `@recovery(...)` | アノテーション | 認識（ジェネレータ対応あり） |
| `@catalog(context=...)` | アノテーション | 認識（ジェネレータ対応あり） |
| `@skip` | アノテーション | 認識（ジェネレータ対応あり） |
| `@typeof(...)` | 要素レベルアノテーション | 認識（ジェネレータ対応あり） |
| `UNTIL(...)` トークン | トークン形式 | 安定 (v2.8+) |
| `NEGATION(...)` トークン | トークン形式 | 安定 (v2.8+) |
| `LOOKAHEAD(...)` トークン | トークン形式 | 安定 (v2.8+) |
| `NEGATIVE_LOOKAHEAD(...)` トークン | トークン形式 | 安定 (v2.8+) |
| `@import` | 文法ディレクティブ | 安定 (v3.0+) |

---

## 完全な例: TinyCalc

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
