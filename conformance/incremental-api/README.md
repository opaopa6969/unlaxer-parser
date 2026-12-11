# snapshot cache と chunk cache の公開操作（#854）

Java `IncrementalApiParityTest`（`-DupdateIncrementalApi=true` で再生成）が
`SnapshotParseCache` と `IncrementalParseCache` で操作列を実行し、Rust
`rust/unlaxer-runtime/tests/incremental_api.rs` が `unlaxer_runtime::incremental` で同じ列を
実行して照合する。操作は `|` 区切り、欄は `,` 区切り: snapshot は `p,uri,version,text,grammar`
（put）、`g,...`（get）、`i,uri`（invalidate）、`all`（invalidateAll）、`clear`。chunk は
`p,text,line`、`g,text`、`has,text`、`clear`。答えは `操作の結果/件数/UTF-16単位数（chunk は
size）/hits/misses`。`split` の行は `splitIntoChunks(source, delimiters)` の結果を `¦` で並べる。
