# 保持した構文木（#211）

`cases.tsv` は、解析のあとに持ち続けた構文木が、解析中の表現によらず同じ論理の木であることを、Java と Rust で共有する。

列は「入力」「木」。木は、規則の一致を `規則名[開始,終了]` と子の並びで書く。位置は code point。`-` は受理しない入力。

- `]` や `?` で終わる入力は、入れ子の候補が最後の 1 文字で失敗して巻き戻る。失敗した枝の節が残れば、木が変わる。
- `é` は UTF-8 で 2 byte、`😀` は UTF-16 で 2 単位。どちらも 1 code point。
- `Mark` は幅 0 で一致する。

どちらの試験も、全入力の木を作って解析の文脈を閉じ、複数の thread から同時に読んで比べる。Rust はさらに、1 要素の一覧が
余分な容量を持たないことを確かめる。

```sh
mvn -pl unlaxer-common,unlaxer-dsl -am test -Dtest=RetainedCstConformanceTest -Dsurefire.failIfNoSpecifiedTests=false -DrustConformance=true
```
