# 入れ子の LongestChoice

`cases.tsv` は Java の直接入口と Rust の全入力入口で使う共通の文法と期待値。
各段の候補は、下の段と短い sibling。最下段は terminal から始まる。
`tie` は最外周の sibling を同じ長さにし、宣言順の勝者を検査する。
`fallback` は最外周の第2候補だけが成功する。深さは LongestChoice の数であり、
走査時には terminal も1フレーム使う。`fallback-empty` は最下段に候補がなく、
terminal を追加せずに深さ上限ちょうどで成功する。位置はコードポイント単位。
資源失敗時の両カーソルは Java の公開コンテキストで検査する。

Java の各候補は同じトランザクション状態から試行される。最大の候補を選び、
同じ長さなら先頭を保持する。試行時の登録済み状態や CST をロールバックし、
勝者を再実行してコミットする。状態所有者が公開する checkpoint はロールバック用で、
任意のコールバックを省略できる契約はない。外部の副作用は利用者が管理する。

Java の `ParseOptions.withLongestChoiceAttemptLimit(int)` は、最外周の
パーサー呼び出しの中で、同じ LongestChoice／UniqueLongestChoice を同じ開始位置で評価するときの
候補試行・勝者再実行の合計を制限する。標準値は 1,048,576（2^20）。位置ごとの予算なので、
文書の各位置で choice を使う線形な文法は入力長に関係なく制限されない。診断モードにかかわらず、実際に呼び出す子の
直前で1回ずつ消費し、ロールバックで回数を戻さない。上限を超える前に
`ULX-PARSE-LONGEST-CHOICE-ATTEMPT-LIMIT` で中断し、公開状態をパース開始時へ戻す。
上限を増やすと、その分だけ試行を許す。各子が内部で行う仕事や外部コールバックの
所要時間には、この上限は適用されない。既存の深さ上限は両言語で維持する。
Rust の全入力入口は勝者の状態を保持するため、この文法の18/20段を受理する。
同率のケースは Rust の CST でも第1候補の capture だけが残ることを検査する。
Rust の式入口では checkpoint 数を計測し、深さに比例する上限と両カーソルを検査する。

Rust の Classic 入口（`parse_with_token_mode` の4つの TokenKind と、Classic を選ぶ
`parse_shared_grammar`）は Java と同じく勝者を再実行し、`java` 列の期待値に従う（#1030）。
上限は `ParseOptions::with_longest_choice_attempt_limit`（既定 1,048,576（2^20）、choice と開始位置ごと）で、
超過は `resource_limit`、期待名 `longest-choice attempts within N`、位置は開始のコードポイント位置。
`parse_shared_grammar` は rule と StopInvert の分も式の入れ子 1024 に数えるため、1022 段以上は深さの
資源失敗になる（fallback 形は 1021 段まで受理）。検証は `rust/unlaxer-runtime/tests/classic_longest_work.rs`。
