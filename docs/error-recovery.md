# エラー回復: CSTの継続と評価の境界

Issue: [#331](https://github.com/opaopa6969/unlaxer-parser/issues/331)。
対象はClassicのJava/Rust runtimeと、Java/native Rust両hostのUBNF生成経路。

## 何を回復するか

```ubnf
grammar Statements {
  @root @mapping(Program, params=[items])
  Program ::= { Statement @items };
  @recovery(sync=';')
  Statement ::= 'ok;';
}
```

`ok;bad;ok;`では、正常な前後のstatementに加えて、`bad;`の範囲`[3,7)`を回復CSTに残し、
構文解析を継続する。回復は不正なソースを正しい意味へ変換する処理ではない。
通常のtyped mapperは、回復領域を含む木を`cannot map recovered syntax`で拒否する。
エディタ等はCSTと回復診断、または明示的な[部分AST](#部分ast回復した木を型付きで読む)を扱えるが、
欠損した評価値を黙って作ってevaluatorへ渡さない。

必ず失敗する[`ERROR(...)`](error-elements.md)とは別機能である。
`ERROR`が報告した失敗を外側の回復combinatorが回復することはできる。

## 回復モード

childを通常どおり試し、成功すればその結果を保つ。失敗した場合は、その試行のcursor、
capture、scope、登録された利用者状態を巻き戻し、試行開始位置から回復範囲を決める。
回復後の外側が失敗すれば、回復markerも含めて通常のtransactionで巻き戻る。

| UBNF / runtime mode | 同期候補が見つかる場合 | 見つからない場合 |
|---|---|---|
| `sync` / `Sync` | 最も手前のtokenを含めて消費。同位置で複数一致なら最長token | 失敗 |
| `auto`（候補あり）/ `BeforeSync` | 候補の直前まで消費し、候補自体はcallerへ残す。先頭一致で0幅なら失敗 | 失敗 |
| `skip` / `Skip`（候補あり） | 候補の直前まで消費。先頭一致なら1 CP消費して前進する | EOFまで消費 |
| `skip` / `Skip`（候補なし） | 1 CP消費 | EOFなら失敗 |

すべての回復には1 CP以上の前進が必要。空入力からの挿入回復や、欠けた構文要素の合成は行わない。
`Skip`の先頭候補1 CP消費は、その後callerが要求するdelimiterを失わせる場合がある。
その場合は外側が失敗し、回復を含む全試行を巻き戻す。成功を保証する指定ではない。

`auto`は既存の文法走査から後続literal候補を求める。参照直後の要素や参照先の先頭literal、
一部のgroup/反復を調べるheuristicであり、nullableや間接参照を網羅する形式的FOLLOW集合ではない。
候補が得られなければ、従来どおり`;`を含めて消費する同期回復へfallbackする。
既知の候補がある場合にまでdelimiterを消費していた旧Java生成処理は修正した。
文法にとって重要な境界は、明示的な`sync`とrule構造で定義できる。

## 同期tokenとUnicode

UBNF `sync=';,}'`はカンマ区切りlistとして解釈し、各片をJava `String.trim()`相当でtrimする。
空片は捨てる。カンマそのものをこの構文で指定するescapeはない。

空白だけの片は、改行（LF・CR）を含むときだけ同期tokenになる。
片の両端から改行以外の空白を除いた残りがtokenである（#1212）。`sync='\n'`は、誤りのある行を飛ばして次の行から続ける。

| 書き方 | 同期token |
|---|---|
| `sync='\n'` | LF |
| `sync='\n,;'` | LFまたは`;` |
| `sync='\r\n,\n,\r'` | CRLF・LF・CRのどれでも1つの改行として読む |
| `sync='\n;'` | `;`だけ。ほかの文字と同じ片の両端にある改行は、従来どおり除く |
| `sync=''`、`sync=' '`、`sync='\t,'` | なし。生成と`check`が`E-ANNOTATION-RECOVERY-SYNC`で拒否する |

改行は正規化しない。

- `'\n'`だけでも、CRLFの行は末尾のLFまで回復範囲に入る（CRは飛ばした範囲に含まれる）。CRだけの改行では止まらない。
- `'\r'`だけを書くと、CRLFの行ではCRの直後から再開し、LFが次の要素の先頭に残る。CRも扱うなら、`'\r\n'`を一緒に書く。
  同じ位置では最長のtokenを選ぶので、CRLFは1つの改行になる。
- 回復しない行のCRLFは、文法の側で受理する必要がある（例: `token NL ::= '\r\n' | '\n' | '\r'`）。

書いた値がすべて空のとき、以前は黙って`;`にしていた。`;`で同期する意図なら`sync=';'`と書く。
`auto`で後続候補がないときの既定`;`は変わらない。宣言したtokenの名前を渡す形（`sync=NL`）はない。
NBSP/EM SPACEはJavaの`trim()`では除去されないため同期tokenとして残す。native frontendも揃える。

正規化後の重複tokenと、低水準APIで直接与えた空文字tokenは拒否する。
生成時には両hostで拒否する。手書きAPIではJavaは構築時の例外、Rustはparse時の失敗となる。
手書きSync APIでの空listは合法だが、child失敗時に回復できる同期点はない。
探索用のUTF-8/UTF-16位置と、公開cursor/spanのUnicode code point数を混同しない。
同期tokenが補助文字を含む場合や、その手前に補助文字がある場合も過剰消費しない。

## 公開APIと状態

- Java: `SyncPointRecoveryParser`と生成wrapper。`RecoveryDiagnostic.from(context)`または
  `RecoveryDiagnostic.from(token)`から`start/end/message`を取得する。専用markerは
  `ErrorMessageParser`の派生で、消費した回復領域全体をsourceとして持つ。
- Rust: `Expr::Recovery` / `Expr::recover`、`RecoveryMode::{Sync,BeforeSync,Skip}`。
  `ParseContext::recoveries()`と`Tree::recoveries()`から`RecoveryDiagnostic`を得る。
  `RECOVERY_ERROR_RULE`のCST markerとmessage/spanを保持する。
- owned Treeの回復記録はそのrootに属するもの。以前の別parseの回復や、捨てた枝を含めない。
  保持した木の記録は、その後のcontext操作で書き換わらない。
- 回復は構文診断であり、scopeの意味診断とは別に保持する。失敗探索のnative expected候補とも別である。
  childの構文失敗履歴は消さない。同期点より先で失敗したchildの最遠位置が、後続のfatal診断に残る場合がある。

Java `MatchOnly` 内の回復は消費cursorを進めず、既存の照合cursorだけを進める。
Rust `Ahead` は照合cursorも戻す pure PEG の契約であり、Java の対応入口は `PegLookahead`。
Classic の `MatchOnly` に対応する Rust `.match_only()` は #571 で実装済みで、
この別 API 間の cursor 差を汎用伝播の未対応とは数えない（[既知差台帳](parity-ledger.md)）。
どちらも外側へ回復markerを公開せず、回復できるchildの先読みは成功する。

生成rootもrule参照も同じ回復wrapperを使う。正常時のAST形状は変えない。
回復済みCSTに対する通常のroot/subtree mapping、source-based typed parseは拒否する。
Javaの生成`diagnose`は全入力を回復込みで受理した場合に`recovery`分類を返し、
全件の位置とmessageは上記CST/context APIから得る。Rustの構文parseは回復を含むTreeを
成功として返すので、`recoveries()`を確認する。通常mapperは同様に拒否する。
Javaの`recovery`分類では`offset`が最初の回復領域の開始、`farthestOffset`がその終了、
`expected`が回復messageであり、通常の`syntax`分類の最遠失敗位置とは区別する。
後続に未消費入力があれば`trailing_input`、外側が失敗すれば`syntax`を優先する。

回復の先頭はchildのFIRST集合だけでは予測できないため、候補除外は保守的に無効化する。
回復を含むruleはsafe memoの対象外とし、成功時の回復情報をmemo hitで消失させない。
診断policyを変えても回復message/spanは収集し、通常の失敗時詳細化とは別に扱う。

生成mapperの回復検査は、明示的な回復または不明なcustom parser経路がある場合に残す。
Javaでは外部Simple token・adapter・importを保守的に扱い、閉じた生成文法だけCST走査を省く。
RustではIRのRecoveryまたはCustomTokenが検査を必要とする。custom parserの内部で回復する場合も
通常ASTへ黙って渡さない。任意の動的なparser書換えや、利用者が偽造したTreeの正しさまで保証しない。
Javaで必要になるCST走査の費用は本機能の性能改善を意味せず、ここでは速度向上を主張しない。

## 部分AST: 回復した木を型付きで読む

`@recovery`を使う文法の生成mapperには、通常のmapperとは別の入口がある（#1060）。

- Java: `XxxMapper.mapRecoveredToken(Token)` → `org.unlaxer.mapper.RecoveredAst<XxxAST>`
- Rust: `mapper::map_recovered(&Tree)` → `unlaxer_runtime::mapping::recovered::RecoveredAst<Ast>`

どちらも、構文解析が受理したcommitted rootを受け取る。全入力を消費したかは呼出し側が確かめる。
通常のmapper（`parse` / `mapParsedToken` / `map` など）は、これまでどおり回復を含む木を拒否する。
回復のない木に使うと、通常のmapperと同じASTが1つの`Complete`として返る。

冒頭の`Statements`で`ok;bad;ok;`を読むと、次の形になる。

```text
Partial Program [0,10)
  items: Complete Statement [0,3)        ← 通常のmapperと同じ型付きAST
         Error    Statement [3,7) 診断0  ← 飛ばした範囲。値は作らない
         Complete Statement [7,10)
```

`RecoveredAst`は、rootの値の並び`roots`と、原文順の診断`diagnostics`（位置とmessage）を持つ。
`@mapping`のあるrootなら値は1つで、ない場合は複数になりうる。値は次の4種類である。

| 値 | 意味 |
|---|---|
| `Complete` | 回復を含まない規則。通常のmapperが作る型付きAST、規則名、型名、CP span |
| `Partial` | 回復を含む`@mapping`規則。宣言順の全fieldと、どのfieldにも入らない`errors` |
| `Error` | 飛ばした範囲。診断番号、規則名、置き換わった型名（`@mapping`規則自身が回復したとき）、CP span |
| `Text` | ASTのnodeを含まないcapture。両端のU+0000〜U+0020を除いた原文とCP span |

`Partial`の各fieldは、captureした値を完了順に並べたlistである。空のlistは、その候補でcaptureが
なかったことを表す。値が`Error`だけのfieldが「欠落」で、正常な値と`Error`が並ぶこともある。

- `@leftAssoc`等の畳み込み、`@nestedCaptures`のcontainer、数値・enum・引用符の値変換は、
  `Complete`の中だけで行う。`Partial`に同じ形を作ると、欠けた値を推測することになるためである。
- `@mapping`のない規則は通り抜ける。`@skip`規則の中の正常な値は捨てるが、回復した範囲は`errors`に残す。
- `Complete`の中の値変換が失敗した場合（i32に入らない数値など）は、通常のmapperと同じ失敗で全体を拒否する。
  走査の上限も通常のmapperと共有する。
- 回復できずに構文解析が失敗した入力には、木がないので部分ASTもない。
- `@recovery`のない文法には出さない。custom parserだけが回復しうる文法は、拒否の検査だけを持つ。
- evaluatorや生成LSP/DAPは、この値を自動では使わない。

## 検証と互換性

[共通corpus](../spec-corpus/recovery/README.md)は20文法52入力 × 6設定と、部分ASTの6文法29入力 × 6設定。
空の`sync`の拒否は`invalid.json`の4文法で、両hostの生成と`check`（`java` / `rust`）を比べる。
両hostの全5生成file一致、javac/rustc実行、JVM-free生成・実行、両cursor・全回復span/message、
scope状態、正常AST/span、回復時mapping拒否を比較する。
runtime単体では利用者状態、capture、lookahead、外側rollback、longest choice、snapshotも検証する。

```sh
RUSTUP_TOOLCHAIN=1.85.0 mvn -B -pl unlaxer-common,unlaxer-dsl -am test \
  -Dtest=RecoveryConformanceTest,RustUbnfFrontendConformanceTest,RustPortabilityConformanceTest \
  -DrustConformance=true -Dsurefire.failIfNoSpecifiedTests=false
cargo +1.85.0 test --workspace --locked --manifest-path rust/Cargo.toml
```

CIは`unlaxer-dsl/target/rust-recovery.tsv`を必須artifactとする。
旧Javaからの変更は、補助文字の位置修正、同位置同期tokenの決定性、空token拒否、SKIP生成の修正、
root annotationの有効化、全幅marker、AUTOのdelimiter保持、回復時の明示診断とmapping拒否である。
旧来の「回復したなら通常ASTも必ず作れる」という扱いには依存しないこと。

部分/error ASTは #1060 で、編集後の部分CST再接合は #1062 で実装した。
汎用consume/invert伝播は #571、snapshot/chunk cache は #546、Rust LSP/DAP の基本transportは
#451 / #462 / #463 で対応済み。残る範囲は [既知差台帳](parity-ledger.md) で分けて追跡する。
