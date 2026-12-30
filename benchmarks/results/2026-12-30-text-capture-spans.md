# 文字の capture の位置の表（#1216）を使わないときの費用

Rust の生成 mapper に `map_with_source_map` を足した。使わない人の `map` の命令数と、生成物の大きさを比べた。

- 比べたもの: 前 = `55e0480e`（master）の native 生成器と runtime、後 = #1216 のブランチ。
- 文法: `spec-corpus/text-capture-spans/corpus.json` の `Shapes`（文字の capture が単独・list・optional・入れ子の container・mapped node の中にある）と `Pos`（issue の文法）。
- 入力: `Shapes` は `"doc (" + "ab, "×3000 + ") : 😀 <abc> <> [ " + "x , "×3000 + "y ] " + "a = b ; c = ; "×3000`（約 15,000 個の文字の capture）。`Pos` は `  abc /* x */ = de`。
- 計り方: `rustc -C opt-level=3`（1.100.1）。1 回解析した木を `map` で N 回写す probe を、`benchmarks/tools/instruction-count.c` で N=21 と N=1 で数え、差を 20 で割った。2 回計って差は 0.001% 以下。

## `map` 1 回の命令数（Shapes）

| 使い方 | 前 | 後 | 差 |
|---|---:|---:|---:|
| 生成コードを bin に置き、`map` だけを使う | 45,939,506 | 45,966,575 | +0.06% |
| 生成コードを lib crate に置き（`map_with_source_map` もコンパイルされる）、`map` だけを使う | 46,260,966 | 46,318,007 | +0.12% |
| 同じ bin で `map` と `map_with_source_map` の両方を使う（`map` の側） | 45,939,506 | 46,324,092 | +0.84% |
| `map_with_source_map`（参考） | — | 49,237,470 | `map` の +7.2% |

`Pos` は入力が短く、`map` 1 回の差は数百命令（起動の揺れの範囲）。

## 生成物の大きさ

| | 前 | 後 |
|---|---:|---:|
| `Shapes` の `mapper.rs` | 16,630 B | 17,720 B（入口 2 つと doc） |
| `Pos` の `mapper.rs` | 9,322 B | 10,137 B |
| `parser.rs`・`ast.rs`・`evaluator.rs`・`mod.rs` | — | 両文法とも同じ byte 列 |
| `map` だけを使う bin（strip 後、`Shapes`） | 1,133,600 B | 1,135,440 B（+0.16%） |
| `map` だけを使う bin（strip 後、`Pos`） | 1,084,248 B | 1,085,208 B（+0.09%） |

`Ast` の型は変わらない。`map` の中の文字の capture は `Context::owned_text` を通るが、位置の表を作らないときは `to_owned()` と同じ処理になる。
