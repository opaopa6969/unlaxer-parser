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
