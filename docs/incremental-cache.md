# Snapshot cache と編集後の増分解析

Java / Rust は次の 3 つを提供する。

| 機能 | 再利用の単位 | 編集したとき |
|---|---|---|
| [`IncrementalParser`](#編集後の増分解析) | 指定した規則の部分 CST | 編集の影響を受けない部分 CST を再配置・接合し、残りを解析する |
| [`SnapshotParseCache`](#snapshotparsecache) | 同一 snapshot の全文結果 | 全文を解析し直す |
| [`IncrementalParseCache`](#既存-chunk-api-の範囲) | 呼び出し側が分割した chunk | 呼び出し側が管理する |

chunk の一致だけで文書全体の受理結果を決定してはならない。

## 編集後の増分解析

Java: `org.unlaxer.parser.incremental.IncrementalParser`

Rust: `unlaxer_runtime::incremental::IncrementalParser`

1 つの文書を編集しながら繰り返し解析する。結果の CST・位置・診断は、その時点の原文を最初から
解析したものと同じになる。`units` には、部分 CST を再利用する規則を渡す。文や宣言のように、
繰り返しの要素になる規則を選ぶ。

```java
var parser = new IncrementalParser(Parser.get(StartParser.class), Set.of(StatementParser.class));
parser.parse("a = 1; b = 2;");
var outcome = parser.edit(List.of(new LanguageRegions.Edit(new DocumentSnapshot.Span(4, 5), "10")));
```

```rust
let mut parser = IncrementalParser::new(&grammar, root, true, &["Statement"])?;
parser.parse("a = 1; b = 2;");
let outcome = parser.edit(&[Edit { span: Span { start: 4, end: 5 }, replacement: "10".into() }])?;
```

位置はすべて code point。`edit` は現在の原文に対する、互いに重ならない編集の列を受け取る。
不正な編集は、文書も保持した部分 CST も変えずに失敗する。`parse` に全文を渡したときは、
前の原文との共通の先頭と末尾を除いた範囲を 1 つの編集とみなす。

### 再利用の範囲

各単位の解析では、到達した最も遠い位置を記録する。捨てた選択肢、先読み、空白とコメントの
走査も含む。これに、cursor を動かさずに読める余裕（8 code point。より長い literal を持つ文法ではその
長さ）を足したところまでを、その単位の**依存範囲**とする。編集ごとに、保持した部分 CST を次のように扱う。

| 部分 CST と編集の関係 | 扱い |
|---|---|
| 依存範囲が編集の開始以前に終わる | 保持する |
| 開始が編集の終わり以後 | 増減した長さだけ位置をずらして保持する |
| それ以外 | 破棄し、`invalidated` に数える |

解析中に単位の規則を同じ位置で評価するとき、保持した部分 CST があれば、規則を評価せずに
それを接合する。開始位置での規則の呼び出しの深さが記録したときより深い場合は、
深さの上限の判定が変わるので再利用しない。

| `mode` | 意味 |
|---|---|
| `initial` | 最初の解析、または `invalidate()` の後の解析 |
| `incremental` | 依存範囲の外の部分 CST を再利用できる解析 |
| `unknown-dependency` | 依存範囲が確定できない文法。**常に全文を解析する** |
| `failure` | 編集後の原文が受理されない。診断は**全文解析**のもの |

`reused` は最終的な CST に残った再利用部分（最も外側）、`reparsed` はその補集合で、どちらも
現在の原文の位置を使う。失敗しても原文と保持した部分 CST は残るので、次の編集で直せば再利用が続く。
保持する部分 CST は 65,536 個までで、超えた分は毎回解析する。
資源の上限に達したときも全文解析の結果を返す。文法の外の状態が変わったときは `invalidate()` を呼ぶ。

### 依存範囲が確定できない文法

次のどれかに当てはまる文法は `unknown-dependency` になる。

- 開始規則から到達する範囲に、成功 memo の[安全性の証明](pure-success-memo.md)がない規則がある
  （capture の比較、scope、`@declares`、callback、未知の parser など）。
- `@longest` または予測分岐を含む。採用しなかった選択肢の到達位置が結果を左右する。
- 行頭・source 先頭など、開始位置より前の原文を見る parser を含む。
- Rust ではさらに、`UNTIL` 系、grapheme 境界、code block の開始と終了、lexical mode を含む。

Java では `token X = <class>` が任意の class を参照するため、`@memoSafeToken: X` を
付けないと `unknown-dependency` になる。Rust の組み込み token は監査済みなので、この宣言がなくても
増分解析できる。どちらの場合も CST・位置・診断は全文解析と一致する。

生成 LSP は、引き続き全文を解析する。`IncrementalParser` を LSP の
増分同期に接続することは、この機能の範囲に含まない。

## SnapshotParseCache

Java: `org.unlaxer.parser.incremental.SnapshotParseCache<T>`

Rust: `unlaxer_runtime::incremental::SnapshotParseCache<T>`

鍵は snapshot の **URI、version、原文全体**と、明示した grammar / profile / state
revision の完全一致。grammar revision には使用する entry、文法定義、解析オプションを、
state revision には結果に影響する外部状態を含める責任が呼び出し側にある。
同じ version で原文が変わっても miss。同じ原文で version だけが変わっても miss。
同時に存在する異なる snapshot は、それぞれ独立した結果を保持できる。

```java
var cache = new SnapshotParseCache<String>(64, 8192, value -> value);
var revisions = new SnapshotParseCache.Revisions("grammar-v2/root/options", "profile-v1", "symbols-v7");
String result = cache.getOrCompute(snapshot, revisions, () -> parseToImmutableResult(snapshot));
```

```rust
use unlaxer_runtime::incremental::{Revisions, SnapshotParseCache};
let mut cache = SnapshotParseCache::<String>::new(64, 8192);
let revisions = Revisions {
    grammar: "grammar-v2/root/options".into(),
    profile: "profile-v1".into(),
    state: "symbols-v7".into(),
};
let result = cache.get_or_try_compute(&snapshot, &revisions, || parse_to_owned_result(&snapshot))?;
```

- Java は渡した copier、Rust は `Clone` で store / hit の双方をコピーする。
  可変値は独立したコピーになる copier / Clone が必要。immutable な値は共有してよい。
  活動中の `ParseContext`、外部の可変 object を共有する AST、浅いコピーしかできない
  side-map を含む Token を、そのまま安全な cache 値と見なしてはならない。
- 計算が Java で throw / Rust で `Err` なら新しい結果を保存しない。以前の entry は保持。
  構文不成立を表す所有済みの通常値は保存できる。cache は副作用の再生や外部状態の
  rollback を行わないため、計算は再利用可能な純粋な観測結果を返すこと。
- `invalidate(uri)` はその文書の全 entry、`invalidateAll` / `invalidate_all` は全 entry を
  破棄する。これらは統計を維持し、`clear` は統計も 0 に戻す。
- 件数と保持原文の UTF-16 単位総数を制限する。LRU で退避し、上限を単独で超える文書は
  計算しても保持しない。件数 0 は cache 無効化。空文書は source 上限 0 でも件数上限内で
  保存可能。URI・revision・任意の結果 payload の heap サイズを制限する API ではない。
- Java 操作は synchronized。Rust は `&mut self` で排他的に使用し、共有時は呼び出し側で
  Mutex などを使用する。Rust の検索は最大 entry 数に制限された線形探索で、原文は厳密比較。
- snapshot の不正 UTF-16 は Java の `DocumentSnapshot` が拒否する。Rust `String` は
  有効な UTF-8 のみ。原文の正規化や CRLF の LF 化はしない。

## 生成 classic LSP

両版とも cache 上限は 128 entry / 原文 1,048,576 UTF-16 単位。
同じ snapshot の didSave / 再検証では結果を再利用し、新 version の didOpen / didChange、
close、成功した設定更新、明示した state の無効化で再解析する。古い version や full-sync
契約に反する ranged change は文書と version を更新しない。provider の追加診断や
semantic query はこの構文 cache の対象外で、その都度実行する。

Java の `parseDocument` / `parseDocumentIncremental` は同じ安全な全文 cache を使う。
`parseCacheStats()` / `invalidateParseCache()`、必要に応じた `parseStateRevision()` を提供する。
不明な外部 token/parser や import がある文法では既定で cache を無効化し、host が契約を
保証するときだけ `parseCacheEnabled()` を override できる。既存の `DocumentState.cache()`
は互換性のため残すが、生成 LSP は chunk を蓄積しない。parse 計算が例外で終了した場合は
文書と version を commit せず、`ParseContext` も close する。

Rust `GrammarBackend` は callback のない文法だけを自動 cache 対象とする。実際の
`SharedGrammar` の強参照、root、空白設定を鍵に含め、同じ pointer の再割当てや mutable
更新を誤って同一文法と扱わない。`Custom` / `CustomWith` は診断再試行の安全性とは別に
cache 対象外。新しい expression kind も、明示的な安全性監査で許可するまでは自動 cache の対象外とする。
未知の種類を安全とみなす既定値は設けない。一般の `Backend` は既定で opt-out で、純粋性を保証する host だけが
`validation_cache_key()` と revision を返せる。`Server::backend_mut()` は変更前に cache を
無効化する。`validation_cache_stats()` / `invalidate_parse_cache()` も提供する。

## 既存 chunk API の範囲

Java `IncrementalParseCache`、Rust `incremental::IncrementalParseCache<T>` は共通の
quote-aware 分割、text 完全一致の put/get/isCached/clear、hit/miss 統計を提供する。
既定上限は 1024 entry / 原文 1,048,576 UTF-16 単位で、constructor で変更可能。
区切りは単一 UTF-16 unit の文字だけで、引用符・backslash escape を扱う。言語固有の
comment や括弧の入れ子、複数文字や補助平面文字の区切りは扱わない。

chunk の再利用は、独立に解析できる文法・状態・source 座標を呼び出し側が保証した場合
だけ有効。Java は互換性のため Token を参照で返し、Rust は所有値を Clone して返す。
Java の hash は補助情報として残すが、lookup は原文完全一致に変更した。不正 UTF-16 が
UTF-8 化で同じ置換 byte になる場合も異なる原文を取り違えない。

## 共通証拠

- `spec-corpus/incremental-splicing/edits.json`: 増分解析の 3 文書の編集列。挿入・削除・置換・複数編集・
  不正な編集、CRLF、非BMP、閉じない block・コメントによる依存、失敗後の再編集、`@longest` による全文解析を、
  生成 Java / Rust で実行する。mode・`reused`・`reparsed`・`invalidated`・AST・失敗位置を期待値と、
  CST・AST・診断を全文解析の結果と照合する。受理・AST の期待値は、unlaxer を使わない
  `generate.py` の参照 reader が計算し、再利用の期待値は手書きする。
- `spec-corpus/incremental-cache/edits.json`: 27 snapshot/edit/revision ケース。insert/delete/
  replace、CRLF、補助文字、EOF、空入力、受理/拒否、grammar/profile/state、並行 snapshot、
  回復を、生成 Java / Rust の全再解析と独立の CST/AST/span/診断/回復期待値と CP/UTF-16/UTF-8 座標に照合。
- `lsp.tsv`: 21 操作。生成 Java LSP と Rust Server の hit/miss/保持数、現文書を同じ oracle
  で比較。設定成功/失敗と外部state revision変更も比較。既存 Content-Length 実通信試験も実行する。
- `chunks.tsv`: 11 分割ケースを両 runtime API で実行。
- copy 分離、例外後の保持、LRU、保持上限、disabled cache、並行 snapshot とカスタム
  parser の外部状態変化は各言語の低水準テストでも検証。

```sh
RUSTUP_TOOLCHAIN=1.85.0 mvn -pl unlaxer-common,unlaxer-dsl -am test \
  -Dtest=SnapshotParseCacheTest,IncrementalParseCacheTest,IncrementalCacheConformanceTest,IncrementalSplicingConformanceTest,ClassicLspProtocolConformanceTest \
  -Dsurefire.failIfNoSpecifiedTests=false -DrustConformance=true
cargo +1.85.0 test --locked --manifest-path rust/Cargo.toml -p unlaxer-runtime --test incremental --test incremental_splice
cargo +1.85.0 test --locked --manifest-path rust/Cargo.toml -p unlaxer-lsp
```

素の Maven 実行では新しい Java oracle を実行し、Rust 生成コードとの cross-check は
`-DrustConformance=true` が必要。

LSP設定の成功時だけcacheを無効化し、設定失敗時は現在の設定とcacheを保持する。
Java/Rustとも外部state revisionが変わるとLSP cacheを全無効化する。
Javaの通知処理は既存の `parseDocument` / `parseDocumentIncremental` overrideを経由し、
例外が返ったときは文書とversionを直前の状態に戻す。`NonOrdered` 内のcustom callbackも
snapshot cache対象外となり、安全性検査が子parserを飛ばさないことを回帰検証する。
