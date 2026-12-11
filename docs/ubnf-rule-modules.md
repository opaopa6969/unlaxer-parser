# 規則の import（rule module）

追跡: #1065。token module の import（[字句 grammar の部品化](declarative-tokens.md#字句-grammar-の部品化と名前空間)、
[package](ubnf-packages.md)）に、規則の import と複数 source の位置を加える。Java と native Rust の共通契約。

```ubnf
// expr.ubnf
grammar Expr {
  @import num from 'number.ubnf'
  @ubnf: v2
  @feature: ruleModulesV1
  @root @mapping(Binary, params=[left, op, right])
  Expression ::= Factor @left { ('+' | '-') @op Factor @right };
  Factor ::= num.Number | '(' Expression ')';
}
```

```ubnf
// calc.ubnf
grammar Calc {
  @import expr from 'expr.ubnf'
  @ubnf: v2
  @package: example.calc
  @root @mapping(Program, params=[value]) Program ::= 'print' expr.Expression @value ';';
}
```

## module 側の宣言

規則を export する module は `@feature: ruleModulesV1` を書く。書かない module は従来どおり宣言的 token だけを持てる
（`E-MODULE: only declarative token modules can be imported: <絶対パス>`）。既存の部品が意図せず規則を公開しないよう、
許可は import する側でなく module 側に置く。

module を読んだ時点で、使わない規則も含めて module 全体を検査する。

| 書けるもの | 書けないもの（拒否） |
|---|---|
| 規則と、その文法上の注釈（`@mapping`、`@leftAssoc`、`@interleave` など） | `@eval`（evaluator） |
| 宣言的 token（`token X ::= ...`） | 従来の host token（`token X = some.Parser`） |
| `@ubnf`、`@feature`、`@whitespace`、`@package`（文字列の設定） | そのほかの設定（`@comment`、`@tokenStream` など） |
| ほかの module の import | `@predicate`（host code）、`@lexicalContext`（token stream） |

evaluator と host code は生成先の言語の class に結び付き、`@comment` と `@tokenStream` は文法全体の入力処理を変える。
どれも module の中だけで意味が閉じないので、import せず、import する側の文法に書く。
`@mapping` の名前から生成する AST class は、import する側の package に作る。

module の中の名前は module の中で解決する。未定義の名前は、import する側に同じ名前があっても捕まえず拒否する。
同じ名前の規則・token の二重宣言も拒否する。

## 合成

- 参照は `alias.Rule`。規則を書ける場所（本文の参照）で使え、token を書く場所（字句式、`@whitespace: alias.X`）では使えない。
- 到達した規則だけを、**元の名前のまま** import する側の末尾へ、参照した順（幅優先）に加える。
  `@root` は外れる。使わない規則は生成物に現れない。
- 同じファイルを別の alias や別の module から import しても、規則は一度だけ加える（diamond）。
- import した規則は自分の module の `@whitespace` を保つ（なければ空白を飛ばさない）。
  import する側の設定は影響しない。`@package` などほかの設定は import しない。
- 名前の衝突は自動で改名せず拒否する。対象は規則名、token 名、`@mapping` の class 名。
- 循環 import は従来どおり拒否する。同じ module の中の再帰は通常の規則と同じ。
- alias は再 export しない。`a.b.X` とは書けない。

import を使わない文法と、token だけを import する文法の生成物は変わらない。

## source ID

import した宣言の出典は、root 文法のディレクトリからの相対パス（区切りは `/`、`../` を含みうる）で表す。
package の中のファイルは `pkg:<id>@<version>/<ファイル>`。root 自身はファイル名。
絶対パスを使わないので、生成物は作業場所に依存しない。

位置は宣言したファイルの Unicode code point の半開区間で、LF / CRLF・非 BMP 文字・コメントを元のまま数える。
UTF-16 の範囲も [source snapshot](ubnf-source-snapshot.md#import-と失敗) の API で取れる。

| 出力先 | import した規則の出典 |
|---|---|
| AST（loader の API） | source ID、CP 範囲、UTF-16 範囲、root の参照位置 |
| `check --format json` | 診断に `"source":"<source ID>"`。`span` はその source の範囲 |
| `generate --target rust` の失敗 | `note: rule X is imported from <source ID> [s,e)` の行 |
| Java の `--generators` の失敗 | 診断の末尾に ` (imported from <source ID> [s,e))` |
| authoring LSP | 診断の range は import する側の最初の参照、message に同じ ` (imported from ...)`。定義・hover は module の宣言 |
| 生成した Rust | `parser::UBNF_IMPORTED_RULES: &[(規則, source ID, start, end)]` |
| 生成した Java | `XParsers.UBNF_IMPORTED_RULES`（`UbnfImportedRule(rule, source, start, end)` の list） |
| `deps inspect` | `definitions` に `"kind":"rule"` の行 |

`UBNF_IMPORTED_RULES` は規則を import したときだけ生成する。Playground の生成物には加えない。

## 拒否

`E-MODULE: <message>: <対象> (<source ID> [s,e))`。`check` では `P-MODULE`。どちらも終了3で、出力先を変えない。

| message | 対象 |
|---|---|
| `setting cannot be imported` | `@設定名` |
| `host token cannot be imported` | token 名 |
| `evaluator cannot be imported` | `@eval on 規則` |
| `host code cannot be imported` | `@predicate on 規則` |
| `token stream cannot be imported` | `@lexicalContext on 規則` |
| `duplicate name in rule module` | 二度目の宣言 |
| `undefined reference in rule module` | 参照した名前 |
| `imported rule name is already used` | 規則名 |
| `imported mapping class is already used` | `class on 規則` |

参照の誤りは位置のない `E-MODULE: undefined imported rule or token: a.X` と
`E-MODULE: imported rule is not a token: a.X`。

規則 module だけを `check` すると、`@root` がなければ通常どおり警告する。`@root` を書いてもよい（import のとき外れる）。
authoring LSP は、規則 module が宣言する名前の rename を断る。ほかの文書から import されている可能性があるため。

## 検証

共通 fixture は [`spec-corpus/rule-modules/corpus.json`](../spec-corpus/rule-modules/corpus.json)。
受理3形（3段の module・diamond・package。CRLF と非 BMP 文字のコメントを含む）は source・元位置・AST を、
拒否23形は exit・stderr・`check` JSON・出力の不変を、手書きの期待値として持つ。

- `RuleModuleConformanceTest`（Java / native Rust の全 CLI、生成物の byte 一致、実行時 AST）
- `rust/unlaxer-generator/tests/rule_modules.rs`（Rust の API）
- `scripts/ubnf_authoring_navigation.py`（両 authoring LSP の実 stdio）
