# 行境界 parser の移植契約 (#848)

基準は master `6bc349c1cf60fc31a7c62fb0bc72a25f5e2f6236`（#855 merge）。
Java/Rust の runtime と frontend は変更しない。`probe.rs` は公開 API のみを使う
実行可能な Rust 移植例であり、runtime に新しい combinator・memo 安全宣言を追加しない。

## 対応範囲

| Java | Rust の実行経路 | 状態 |
|---|---|---|
| StartOfLineParser | `Expr::Custom(bol)` → `LexicalExpression::match_at(Op::BOL)` | 以下の共通契約を検証 |
| StartOfSourceParser | `Expr::Custom(bof)` → `LexicalExpression::match_at(Op::BOF)` | 以下の共通契約を検証 |
| LineTerminatorParser / EndOfLineParser | `Choice([Literal(CRLF), Literal(CR), Literal(LF), Eof])`（`probe.rs::line_end`） | 以下の共通契約を検証。Java の既知欠陥 #861 の30行だけ Java 側の期待値を分ける |
| EmptyLineParser / WildCardLineParser | `composed_line` で BOL、`body.repeat_java_until(line_end().match_only(), 0, None)`、行終端を連結 | 4種類の token kind・invert・開始位置・CST・診断を共通検証 |

6型自身に公開 static method の宣言はない（全API inventoryでも型の6行）。
関連する `Parser.get(Class)`、`getSupplier(Class)`、`get(Supplier)`、`newInstance(Class)`
を6型の全ケースで実行する。Class/Supplier cache の同一性、独立 instance、
`isTokenParsedBySpecifiedParser` / `checkTokenParsedBySpecifiedParser` と
`LineTerminatorParser.isEndOfSource` も観測する。
Rust は factory が構築する Expr と安定したラベルを使い、同一 Expr の再試行を実行する。
JVM の反射・任意 Object 全般の移植は #845/#854 の範囲であり、この4型のために使わない。

## 独立 oracle

`cases.tsv` の1,088行は、17組の入力/開始位置 × 4型 × 4 token kind × invert 2 × reset 2。
Java/Rust の出力から転記・生成した snapshot ではない。次の規則から期待値を記述した。
入力と token テキストは UTF-8 hex、`~` は空文字または空の token forest、位置はすべて CP。

- BOL は CP0 または直前が CR/LF。CRLF の途中も真。StartOfLine の invert=true は常に失敗。
- BOF は CP0、StartOfSource は invert と XOR。両型とも token を作らず cursor を動かさず、失敗候補も追加しない。
- 位置を読むのは正確に `consumed` のときだけ consumed、それ以外（virtual consumed を含む）は matched。
- 行終端は CRLF → CR → LF → EOF の順序付き選択。EOL の語彙境界検査とは違い改行を消費する。
  invert は各候補へ伝播する。EOF は Classic の `Any.zero_match()` であり、invert=true では途中でも零幅成功し得る。
- 候補の transaction は reset=true なら matched を consumed に戻す。成功した consuming leaf は consumed から長さを進めて matched も揃える。
- 診断は成功の最大到達位置と失敗候補の最大位置を区別する。失敗候補があればその CP を採用し、
  EOF の zero-match は試行を戻した frame の位置で失敗する。先に成功した遠い先読みを失敗位置へコピーしない。
- virtual kind の零幅 token（EOF など）は、Java の detached source と同じく CP0 の `@0:0` になる。Rust も既存の `TokenSource::Generated { anchor: 0 }` で同じ値を返す。
- 原 CST は **context に commit された token の originalChildren**、reduced CST はその deep copy に
  Java `MetaFunctionTokenReducer` を実際に適用した forest。Rust 側も対応する構造を観測する。
  `LineTerminatorParser` / `EndOfLineParser` と対応 Choice のラベルだけを `Line` に統一し、
  token kind・CP範囲・元テキスト・空 token・子の順序を保持する。返却 Parsed と committed Choice は別である。

memo OFF / SAFE_FAILURES × AUTO / DETAILED / DETAILED_ON_FAILURE で両版を独立に期待値へ照合する。
各行を二重の外側 transaction 内で呼び、両方を rollback して同一 parser をもう一度呼ぶ。
cursor、reset flag、token 数、capture の非漏出、scope 深さ/宣言、ユーザー状態、既存 token metadata の復元を検査する。
対象の4型自体には capture / scope / user state / metadata を書く演算はないので、試行中の値を変更しないことも検査する。
登録した所有値を外側で変更し、target 成功後にも失敗後にも元へ戻ることを検査する。
未登録の任意外部 Object の副作用は契約に含まれない。

`transactions.tsv` の40行では通常の Chain、choice敗者、PEG先読み、
`Chain(subject, NUL)` の実際の外側失敗後の同一 subject 再試行を比較する。
`lexical.tsv` は非BMP・CR/LF/CRLF途中・EOFを含む全CP位置で、
Java `LexicalTokenParser` と Rust `Expr::Lexical` の BOL / BOF / EOL を実行する。
語彙 token は零幅 token を作るが、Classic の StartOfLine/StartOfSource は作らないため adapter で分ける。
新規 UBNF 生成経路は追加せず、既存の declarative-tokens / contextual-lexing conformance も関連検証として実行する。

## 候補の開始位置と診断モード（#861）

直接 context を呼ぶ AUTO は DETAILED に解決される。DETAILED_ON_FAILURE の直接呼出しは再解析せず、診断を記録しない
（両版とも farthest=0、expected なし）。受理・両cursor・元CST・選択した候補は全診断policyで同じである。

Java Choice / PredictiveChoice は、候補の transaction を `begin` した後に実際に読む位置で FIRST を判定する。
親の `resetMatchedWithConsumed=true` のときは consumed、それ以外では呼出しの token kind の cursor を参照する。
候補除外のためだけに transaction を開いたり、実 parser に渡す token kind を変更したりしない。
例: `"x\n"`、consumed=1 / matched=2 / reset=true / kind=matchOnly は、全policyで LF に成功する。
以前は reset 前の EOF を参照して DETAILED_ON_FAILURE だけ失敗したため、#861 で修正した。

- `cases.tsv` は全1088行で主の期待値だけを使う。旧 `java-deferred-defect` 列30行の例外は削除した。
- Rust Classic Choice は token mode で FIRST 除外をしない。Java の欠陥を移植せず、従来どおり主の期待値に照合する。
- PredictiveChoice の literal 候補が誤って除かれ、後続の nullable / Any 候補が先に成功する形も
  [choice-cursor の共通回帰](../choice-cursor/README.md)で固定する。
- Chain は reset=false を設定して自分の transaction を開いてから要素を判定する。
  Occurs は終端がなく consumed=matched のときだけ除外する。LongestChoice / UniqueLongestChoice / NonOrdered は
  この FIRST 除外をしない。TinyExpression 内の旧 ChoiceInterface コピーには FIRST 除外がなく、本修正の対象外である。

## EmptyLine / WildCardLine

#846 の公開 API で、match-only の終端が成功すると反復を止め、呼出し側の
token kind に応じて terminator の試行を commit または rollback する。
その後の行終端は、そのときの cursor から改めて解析する。
EmptyLine は Java と同じ ASCII 空白6文字を body で読み、WildCardLine は任意の1文字を読む。

`composed-lines.tsv` の544行は、当初の独立 corpus と同じ17組の入力・始点を
Java 21 の固定 revision `721a4b1f` で実行して記録した Classic の観測値。
Rust は同じ観測値に照合し、Java の4 factory と両言語の memo 2種・診断3種で実行する。
原 CST は Chain、反復、行終端の名前を対応付け、位置・テキスト・子の順序を比較する。
縮約の移植例は、外側の空 token を除き、反復の子を親に移す。
空でない根の下に残る EOF token の零幅位置も照合する。
外側 Chain・Choice・先読み・失敗後の再試行は、各2型の手書き8行を同じ契約で実行する。

`repeat_java_until` を使わない3案の反例も、両言語で継続して実行する。

1. `BOL; repeat_java(not_ahead(line_end); body); line_end` は通常 consumed の受理と両cursorが揃う。
   しかし反復 body ごとに追加の Chain node が原 CST に残る。`compositions.tsv` は
   空/CR/LF/CRLF/空白/非BMP/EOF/拒否の10行について、その構造差を個別に固定する。
   成功した terminator の内側 Parsed 原 token と、kind で収集済みの外側 CST は区別する。
2. `BOL; repeat_java(choice(match_only(line_end), body)); line_end` では match-only の終端で停止しない。
   `repeat-choice.tsv` の `"\n\nx"` は Java WildCardLine が consumed=0/matched=1 で止まる一方、
   候補式は matched=3 まで進む。EmptyLine は Java成功に対して候補式が失敗する。
3. `BOL; repeat_java(char_class); line_end` は、終端の CR/LF を body の文字クラスから外す（Space は ` \t\v\f`、WildCard は CR/LF 以外）。
   terminator を反復の前に試さない、既存 API で書ける最も近い形。`char-class.tsv` の10行で両言語を実行する。
   consumed / matchOnly の受理・両cursor・原CST（parser ラベルの対応付けのみ）は Java と一致し、案2の `"\n\nx"` の差も消える。
   しかし Java は consumed 系の kind で成功した match-only terminator を commit し、matched cursor を改行の後へ進める。
   virtualTokenConsumed では後続の行終端がその位置を読むので、Java の WildCardLine は `"\r\n"` を C=0/M=0 の EOF で受理し、
   `"😀x\r\n?"` を拒否する。候補式はそれぞれ C=2/M=2、C=4/M=4 で受理する。
   terminator の試行は失敗診断の最遠位置にも残る（例: EmptyLine `"\n"` は Java 1、候補式 0）。

## 実行

- Java: `LineBoundaryConformanceTest` の全7メソッド（Rust連携には `-DrustConformance=true`）。
- Rust: `cargo test -p unlaxer-runtime --test line_boundary`。JUnit からも同じ `probe.rs` を rustc で実コンパイル/実行する。
- CI の Cross-language fixtures と `.github/optin-test-contracts.json` の両方に登録。
- 原CSTの縮約は対象の6型とテストの外側 Chain/Choice に限定した移植例。一般の tag/reducer 契約は #851 で追跡する。
