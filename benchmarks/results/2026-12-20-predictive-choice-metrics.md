# 予測分岐の計測の費用と、TinyExpression での効き目（#204）

2026-12-20。WSL2 の共有ホスト（Core i9、ほかの仕事で load 30 前後）。専用の計測機ではない。
Rust 1.85.0 `-C opt-level=3`、Java 21.0.9。TinyExpression は v3.0.0（`f1fec3bd`）の文法。「注釈あり」は、その写しで
最長一致・結合の注釈がない 25 の選択規則の全部に `@predictiveChoice` を付けたもの。

## Rust: 1 回の解析の命令数

`benchmarks/tools/instruction-count.c` で、21 回と 1 回の差を 20 で割った。`SafeFailures`。前の 2 列は 3 回の中央値。
時間ではないので、負荷の影響はほとんどない。

| 式 | 診断 | 注釈なし | 注釈あり | 注釈あり＋計測（3 回） |
|---|---|---:|---:|---:|
| complex | Detailed | 31.98M | 26.10M (-18.4%) | 27.28M / 27.28M / 27.28M (+4.5%) |
| complex | DetailedOnFailure | 27.08M | 27.10M (+0.1%) | 23.61M / 23.61M / 23.61M (-12.9%) |
| comparison-heavy | Detailed | 26.27M | 14.31M (-45.5%) | 15.10M / 15.10M / 15.10M (+5.5%) |
| comparison-heavy | DetailedOnFailure | 22.84M | 22.85M (+0.1%) | 13.50M / 13.50M / 13.50M (-40.9%) |
| large-match | Detailed | 170.16M | 121.68M (-28.5%) | 123.57M / 123.57M / 123.56M (+1.6%) |
| large-match | DetailedOnFailure | 143.89M | 143.97M (+0.1%) | 105.27M / 105.27M / 105.27M (-26.9%) |
| fraud-1 | Detailed | 56.76M | 50.33M (-11.3%) | 51.58M / 51.59M / 51.60M (+2.5%) |
| fraud-1 | DetailedOnFailure | 47.89M | 47.92M (+0.1%) | 44.55M / 44.55M / 44.55M (-7.0%) |

（計測の列の括弧は、注釈ありとの差）

- 計測の費用は、`Detailed` で +1.6〜5.5%。無効のときは選択ごとの `None` の確認だけである。
- `DetailedOnFailure` では、計測のために FIRST 集合の除外を止めて予測子を使うほうが、命令数が 7〜41% 少ない。計測の費用が負なのではなく、
  この時点の FIRST 集合の除外が、TinyExpression の使う名前付き空白の中では**まったく働いていなかった**ためである。
  #262 で直した（`docs/performance-tuning-ja.md` のケース42）。この表は直す前の値。

## Java: 計測の有無

`conformance/predictive-choice-metrics/grammar.ubnf` の生成パーサー、`if(1),call:abc,<[2]>` を 64 個、`SAFE_FAILURES`・`DETAILED`、
1,500 回の平均を交互に 8 組、後の 3 組。

| 組 | 無効 | 有効 | 確保（無効） | 確保（有効） |
|---|---:|---:|---:|---:|
| 1 | 3,543 µs | 2,781 µs | 4,284,680 B | 4,284,936 B |
| 2 | 3,648 µs | 4,384 µs | 4,284,680 B | 4,284,936 B |
| 3 | 4,039 µs | 5,749 µs | 4,284,680 B | 4,284,936 B |

確保は、解析 1 回につき 256 バイト増えるだけで、選択の回数によらない。無効のときは増えない。時間は負荷の揺れが差より大きく、
この計測からは判定できない。

## 規則ごとの数

列は規則・評価・候補・選択・省略・一度で成功・試し直し。`SafeFailures`・`Detailed`。

### complex

```text
AddOp	25	50	4	4	4	0
ArgumentExpression	17	68	68	0	0	0
BooleanComparable	23	437	70	367	13	10
BooleanFactor	21	84	84	0	0	0
BranchExpression	2	16	14	2	2	0
CompareOp	15	90	4	14	3	0
EqualityOp	10	20	0	0	0	0
Expression	18	108	72	36	18	0
MathFunction	15	210	10	130	10	0
MethodDeclaration	2	8	1	3	1	0
MethodInvocationHeader	14	28	1	1	1	0
MulOp	26	52	1	1	1	0
NumberFactor	66	858	117	741	61	5
NumberReturnType	3	6	2	2	2	0
ReturnType	1	4	1	3	1	0
SliceBaseExpression	21	168	168	0	0	0
SliceBaseReceiver	98	1176	322	854	88	10
SliceExpression	21	42	42	0	0	0
SliceNestedExpression	21	168	168	0	0	0
StringPredicateReceiver	28	112	18	54	18	0
StringTerm	30	480	121	359	20	10
TypeKeyword	7	70	0	0	0	0
VariableDeclaration	3	12	8	0	0	0
```

### comparison-heavy

```text
AddOp	47	94	15	15	15	0
BooleanComparable	16	304	16	288	0	16
BooleanFactor	16	64	64	0	0	0
CompareOp	16	96	22	74	16	0
MethodDeclaration	2	8	0	0	0	0
MethodInvocationHeader	16	32	0	0	0	0
MulOp	63	126	16	16	16	0
NumberFactor	66	858	66	792	66	0
NumberReturnType	2	4	0	0	0	0
SliceBaseExpression	16	128	128	0	0	0
SliceBaseReceiver	16	192	16	176	0	16
SliceExpression	16	32	32	0	0	0
SliceNestedExpression	16	128	128	0	0	0
StringPredicateReceiver	16	64	0	0	0	0
StringTerm	16	256	32	224	0	16
VariableDeclaration	1	4	0	0	0	0
```

### large-match

```text
AddOp	195	390	64	64	64	0
BooleanComparable	65	1235	321	914	64	1
BooleanFactor	65	260	260	0	0	0
CompareOp	64	384	64	320	64	0
EqualityOp	64	128	0	0	0	0
MathFunction	65	910	0	0	0	0
MethodDeclaration	1	4	0	0	0	0
MethodInvocationHeader	65	130	0	0	0	0
MulOp	195	390	0	0	0	0
NumberFactor	260	3380	389	2991	195	65
NumberReturnType	1	2	0	0	0	0
SliceBaseExpression	65	520	520	0	0	0
SliceBaseReceiver	513	6156	2561	3595	512	1
SliceExpression	65	130	130	0	0	0
SliceNestedExpression	65	520	520	0	0	0
StringPredicateReceiver	193	772	192	576	192	0
StringTerm	65	1040	450	590	64	1
TypeKeyword	64	640	0	0	0	0
VariableDeclaration	2	8	4	0	0	0
```

### fraud-1

```text
AddOp	8	16	0	0	0	0
BooleanComparable	139	2641	357	2284	134	5
BooleanFactor	125	500	500	0	0	0
BranchExpression	2	16	14	2	2	0
CompareOp	7	42	3	15	3	0
EqualityOp	30	60	3	3	3	0
MathFunction	24	336	0	0	0	0
MethodDeclaration	1	4	0	0	0	0
MethodInvocationHeader	26	52	0	0	0	0
MulOp	8	16	0	0	0	0
NumberFactor	34	442	67	375	10	24
NumberReturnType	1	2	0	0	0	0
SliceBaseExpression	37	296	296	0	0	0
SliceBaseReceiver	149	1788	411	1377	128	21
SliceExpression	37	74	74	0	0	0
SliceNestedExpression	37	296	296	0	0	0
StringPredicateReceiver	43	172	38	114	38	0
StringTerm	136	2176	588	1588	115	21
TypeKeyword	14	140	0	0	0	0
VariableDeclaration	1	4	0	0	0	0
```
