# 文法バリデーション仕様

> ステータス: draft
> 最終更新: 2026-03-01

## スコープ

このドキュメントは UBNF 文法のバリデーション仕様を定義する。すべてのエラーコード、重大度、カテゴリ、ValidationIssue の形式を含む。

このドキュメントが **扱わない** 範囲:
- アノテーションのセマンティクス詳細（→ [annotations.md](annotations.md)）
- CLI のバリデーションモード（→ [cli.md](cli.md)）

本ドキュメントおよび `ubnf-syntax.md` が単に「拒否する」とだけ記述し、構文解析層と
バリデーション（`GrammarValidator`）層のどちらで拒否するかを明示していない箇所は、
どちらの層で拒否してもツール全体として規範を満たしたものとみなす。個別の箇所が
どちらか一方の層で拒否すると明記している場合はそちらを優先する。

## 関連ドキュメント

- [annotations.md](annotations.md) — 各アノテーションの契約
- [cli.md](cli.md) — `--validate-only`, `--strict` 等の CLI オプション

---

## GrammarValidator

**クラス**: `org.unlaxer.dsl.codegen.GrammarValidator`

文法レベルのセマンティック制約を検証する。ジェネレータが依存する制約を事前に検証し、明確なエラーを報告する。

### API

| メソッド | 動作 |
|---------|------|
| `validate(GrammarDecl)` | `List<ValidationIssue>` を返す（スローしない） |
| `validateOrThrow(GrammarDecl)` | バリデーションエラーがある場合、例外をスローする |

---

## ValidationIssue

**record**: `GrammarValidator.ValidationIssue`

| フィールド | 型 | 説明 |
|-----------|-----|------|
| `code` | `String` | エラーコード（例: `E-MAPPING-MISSING-CAPTURE`） |
| `message` | `String` | 人間可読なエラーメッセージ |
| `hint` | `String` | 修正ヒント |
| `rule` | `String` | 対象ルール名（nullable） |

### 導出プロパティ

| メソッド | ロジック |
|---------|--------|
| `severity()` | コードが `W-` で始まる場合 `"WARNING"`、それ以外 `"ERROR"` |
| `category()` | コードのプレフィックスに基づくカテゴリ判定 |
| `format()` | `message [code: ...] [hint: ...]` 形式の文字列 |

---

## 重大度（Severity）

| 値 | 条件 | 意味 |
|----|------|------|
| `ERROR` | コードが `E-` で始まる | コード生成を中断すべきエラー |
| `WARNING` | コードが `W-` で始まる | コード生成は可能だが注意が必要 |

---

## カテゴリ（Category）

| カテゴリ | コードプレフィックス | 対象 |
|---------|-------------------|------|
| `MAPPING` | `E-MAPPING-` | @mapping アノテーションの制約 |
| `ASSOCIATIVITY` | `E-ASSOC-`, `E-RIGHTASSOC-` | @leftAssoc / @rightAssoc の制約 |
| `WHITESPACE` | `E-WHITESPACE-` | @whitespace の制約 |
| `PRECEDENCE` | `E-PRECEDENCE-` | @precedence の制約 |
| `ANNOTATION` | `E-ANNOTATION-` | アノテーション全般の制約 |
| `GENERAL` | その他 | 一般的な制約 |

---

## エラーコード一覧

### MAPPING エラー

| コード | 条件 |
|--------|------|
| `E-MAPPING-MISSING-CAPTURE` | `@mapping` の `params` に記載されたキャプチャ名がルール本体に存在しない |
| `E-MAPPING-UNLISTED-CAPTURE` | ルール本体のキャプチャ名が `@mapping` の `params` に含まれていない |
| `E-MAPPING-DUPLICATE-PARAM` | `@mapping` の `params` に重複するパラメータ名がある |

### ASSOCIATIVITY エラー

| コード | 条件 |
|--------|------|
| `E-ASSOC-BOTH` | `@leftAssoc` と `@rightAssoc` が同一ルールに使用されている |
| `E-ASSOC-NO-PRECEDENCE` | `@leftAssoc` / `@rightAssoc` が `@precedence` なしで使用されている |
| `E-RIGHTASSOC-NONCANONICAL` | `@rightAssoc` ルールが非正規形（`Base { Op Self }` でない） |

### WHITESPACE エラー

| コード | 条件 |
|--------|------|
| `E-WHITESPACE-GLOBAL-STYLE` | global style が `javaStyle` / `none` 以外、または block 設定 |
| `E-WHITESPACE-GLOBAL-DUPLICATE` | global `@whitespace` が複数ある |
| `E-WHITESPACE-RULE-STYLE` | rule style が `javaStyle` / `none` 以外 |
| `E-WHITESPACE-RULE-DUPLICATE` | 同一 rule に `@whitespace` が複数ある |

style の比較は trim 後、大文字小文字を区別しない。rule の引数省略は `javaStyle`。
`@interleave` との併記は重複ではなく、明示した rule whitespace が優先される。

### PRECEDENCE エラー

| コード | 条件 |
|--------|------|
| `E-PRECEDENCE-NO-ASSOC` | `@precedence` が `@leftAssoc` / `@rightAssoc` なしで使用されている |
| `E-PRECEDENCE-DUPLICATE` | 同一ルールに `@precedence` が複数回宣言されている |
| `E-PRECEDENCE-MIXED-ASSOC` | 同一優先度レベルで左結合と右結合が混在している |
| `E-PRECEDENCE-ORDER` | 演算子ルールの参照先が適切な優先度順序になっていない |
| `E-PRECEDENCE-OVERFLOW` | `@precedence(level=...)` が `2147483647` を超える |

`level` の数字列は構文層で受理し、Java / Java-host Rust / native Rust の検証・生成で
上限を検査する。`0` と `2147483647` は有効、先頭ゼロは値を変えず、任意長の
範囲外の値も未処理例外や構文エラーではなく `E-PRECEDENCE-OVERFLOW` とする。
メッセージは `precedence level exceeds 2147483647 at CP start..end`。
範囲は元ソースの `@precedence` の `@` から閉じ `)` の直後までの 0 始まり半開 CP 範囲で、
外側の trivia は含めず、内部の trivia は含める。非 BMP 文字は 1 CP と数える。
未使用ルールも検査し、Java の公開 AST の `int level` は維持する。
位置を持たない Java AST の overflow sentinel（`Integer.MIN_VALUE`）は CP 範囲なしで診断する。
overflow した level は `E-PRECEDENCE-ORDER` / `E-PRECEDENCE-MIXED-ASSOC` の比較に使わない
（sentinel 同士や sentinel と通常値を比べた二次診断を出さない）。Parser IR export
（`--export-parser-ir`、終了コード 3）と BNF 変換も sentinel を出力せず `E-PRECEDENCE-OVERFLOW` で拒否する。

### ANNOTATION エラー

| コード | 条件 |
|--------|------|
| `E-ANNOTATION-DUPLICATE-INTERLEAVE` / `-BACKREF` / `-SCOPETREE` / `-DECLARES` | 該当アノテーションが1つのルールに複数回宣言されている |
| `E-ANNOTATION-INTERLEAVE-PROFILE` | `@interleave` の `profile` が不正な値 |
| `E-ANNOTATION-SCOPETREE-MODE` | `@scopeTree` の `mode` が不正な値 |
| `E-ANNOTATION-RECOVERY-SYNC` | `@recovery(sync='...')` に書いた値がすべて空（空文字列・空白・タブだけ） |
| `E-ANNOTATION-DECLARES-CAPTURE` | `@declares(symbol=...)` の対象captureが同じルール本体に存在しない |
| `E-ANNOTATION-BACKREF-CAPTURE` | scopeの有無によらず`@backref(name=...)` の対象captureが同じルール本体に存在しない |
| `W-ANNOTATION-IGNORED`（WARNING） | 生成器が使わない Simple annotation（`@nestedCaptures` / `@autoCommit` 以外）。生成は続ける。`GrammarValidator` ではなく、CLI の検証報告が生成の警告（`GenerationWarnings`）から位置付きで載せる（[契約](../../docs/simple-annotations.md)、#715） |
| `W-COMMENT-IGNORED`（WARNING） | 全体の `@whitespace: javaStyle` と併記した `@comment` が `line: '//'` 1つ以外の形・重複（subject `comment`）。生成は javaStyle 単独と同じ。`GrammarValidator`（UBNF LSP の診断）が返し、CLI の検証報告は生成の警告（`GenerationWarnings`）の位置付きの行だけを載せる（[契約](../../docs/rule-trivia.md#global-comment712)、#748 / #777） |

### BOUNDED エラー（量指定子 `{n}` / `{n,m}` / `{n,}`）

| コード | 条件 |
|--------|------|
| `E-BOUNDED-INVALID` | `{min,max}` の `min > max`（逆順） |
| `E-BOUNDED-OVERFLOW` | `min` / `max` が 32bit 符号付き整数の範囲外 |

`ubnf-syntax.md` の `Quantifier` production は構文としては `min > max` や範囲外の
整数値を制約しないが、この2つはバリデーション層で拒否する。

`E-BOUNDED-OVERFLOW` は `{n}` / `{n,m}` / `{n,}` の明示された各境界に適用する。
`2147483647` は受理し、`2147483648` 以上（任意長の数字列を含む）は拒否する。
先頭のゼロは値を変えず、省略された上限は overflow としない。
ソースから解析した反復の診断には、元ソースの反復式全体（被反復要素から量指定子の
閉じ `}` まで。外側の空白・capture suffix は除く）の 0 始まり半開 CP 範囲を
`at CP start..end` として含める。非 BMP 文字は 1 CP と数える。
Java、Java-host Rust、native Rust の validator / generator に共通し、
未使用ルールやゼロ回反復の内側も検証する。Java の AST を直接構築して origin がない場合は
CP 位置を付けず、Rust は AST に明示された span を使う。
既存の Java の int 境界 API と開放上限の表現は維持する。

逆順と overflow が併存するときも同じ走査で診断する。ルール宣言順に、各本体を
左から右の深さ優先・親から子の順で検査し、同じ量指定子では overflow を逆順より先に判定する。
Java validator はこの順の一覧、各 generator / Rust lowering は最初の診断を返す。
逆順の生成診断は `E-BOUNDED-INVALID: rule NAME has BoundedRepeatElement with min=N, max=M`。
量指定子の検査は precedence overflow の検査より先に行う。
共通 oracle は [precedence-overflow/corpus.json](../../conformance/precedence-overflow/corpus.json)（#802）。

---

## バリデーション結果の集約

- バリデーションは grammar ブロック単位で実行される
- 複数の grammar ブロックのバリデーションエラーは集約されて1つのエラーとして報告される
- JSON レポートでは `issues[]` エントリが構造化メタデータを含む:
  - `rule`, `code`, `severity`, `category`, `message`, `hint`, `grammar`
- `issues[]` の順序は決定的（`grammar`, `rule`, `code`, `message` でソート）（MUST）
- レポートには集約サマリーが含まれる: `severityCounts`, `categoryCounts`

---

## 現在の制限事項

- 警告コードは限定的（大部分がエラーコード）
- トークン解決のバリデーション（パーサークラスの存在確認）は未実装

## 変更履歴

- 2026-03-01: 初版作成
- 2026-10-24: `W-ANNOTATION-IGNORED` を追加（#715）
- 2026-09-24: エラーコード名を `GrammarValidator` の実装に合わせて訂正
  （`E-MAPPING-EXTRA-CAPTURE` → `E-MAPPING-UNLISTED-CAPTURE`、
  `E-ASSOC-WITHOUT-PRECEDENCE` → `E-ASSOC-NO-PRECEDENCE`、
  `E-RIGHTASSOC-NON-CANONICAL` → `E-RIGHTASSOC-NONCANONICAL`、
  `E-PRECEDENCE-WITHOUT-ASSOC` → `E-PRECEDENCE-NO-ASSOC`、
  `E-PRECEDENCE-MIXED-LEVEL` → `E-PRECEDENCE-MIXED-ASSOC`）。検出条件自体は変えず、
  仕様書の表記のみ実装と一致させた（issue #277）。

## Unicode code point escape

`@ubnf: v2` / `@ubnf: 2` の `CHAR_RANGE` / `NEGATION` 引数は、frontendで
raw quoteを一度だけdecodeして検証する。Javaはコード付き`IllegalArgumentException`、
Rustは同じコード付き`InvalidValue`診断を返す。CP spanは失敗した引数のquoted literal全体で、
半開区間。line/columnは1始まりのcode point単位、CRLFは1改行である。
補助面の文字が手前にあってもUTF-16/UTF-8 offsetを混同しない。

| コード | 拒否する条件 |
|---|---|
| `E-TOKEN-ESCAPE-LENGTH` | fixed形式が4桁に不足、braced形式が閉じていない／0桁／7桁以上 |
| `E-TOKEN-ESCAPE-HEX` | ASCIIの0-9/a-f/A-F以外を含む |
| `E-TOKEN-ESCAPE-RANGE` | U+10FFFF超 |
| `E-TOKEN-ESCAPE-SURROGATE` | U+D800..U+DFFFの単独code point |
| `E-TOKEN-RANGE-BOUNDARY` | 展開後の境界がscalar 1個ではない |
| `E-TOKEN-RANGE-ORDER` | minimum > maximum |
| `E-TOKEN-RANGE-SURROGATE` | 境界間にsurrogate区間を含む |

v1のescape処理とBMP境界制約を維持する。不正なv2 escapeをv1へfallbackしない。
`GrammarValidator`もv2のプログラム的に構築されたBMP範囲がsurrogate区間を含む場合を拒否する。
