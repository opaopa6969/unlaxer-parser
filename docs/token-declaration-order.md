# token 宣言と規則の並び（#1215）

Classic UBNF では、grammar 内を import → 設定 → token 宣言または規則宣言の順に読む。
token 宣言と規則宣言は交互に置いてよい。規則のあとにも token 宣言を受け付ける案を選ぶ。
規則の近くに、その規則で使う token をまとめたい用途に対応するためである。
既存の文法は引き続き受理し、`token ::= 'a';` も名前が token の規則として扱う。

AST の tokens と rules は、それぞれソース上の宣言順を保つ。
token を前に集めても各一覧の順序を変えなければ、生成物は同じになる。
ソース位置は移動前の実際の宣言位置を保持する。
Java / native の生成器・check・authoring LSP に共通の frontend で適用する。

Classic（このリポジトリ）を正本とし、受け付ける側の ubnfc には
[対応 issue #301](https://github.com/opaopa6969/ubnfc/issues/301) を設けた。
ubnfc 側の対応はその issue で追跡する。

## 実装と回帰試験

Java は token 宣言と規則を同じ反復で読み、宣言の選択では解析フレームを増やさない。
これにより、既存の規則本体の深さ上限を保つ。native の診断再現用 graph も
Java の構造から再生成し、この選択を同じように扱う。
Rust は `token` の次に識別子がある場合だけ token 宣言として読み、
`token ::= 'a';` を規則として扱う。

`spec-corpus/token-declaration-order.json` を生成器・check・authoring LSP で共有する。
規則のあと、交互の配置、従来の `=`、コメントと Unicode、複数 grammar を含み、
Java / Rust の AST・生成物の並べ替え前後の一致を確かめる。
ソース位置は共通入力の全ノードについて、LF / CRLF の両方で比較する。
import → 設定の順序と、宣言開始後に設定を置けない制約は、共通の拒否入力で検証する。
