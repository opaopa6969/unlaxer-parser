# Memoized results and resource depth

`cases.tsv` is read by Java `MemoResourceDepthTest` and Rust `memo_resource_depth`.
Each host evaluates all 12 cases under OFF/SAFE_FAILURES and all three diagnostic
policies (72 normal observations per host). Rust additionally executes the same
72 observations through the Classic consumed-token entry. Normal and Classic
same-depth, shallower and deeper rows require nonzero actual success and failure hits;
only a retry that would exceed the limit misses. Java uses its consumed-token parser entry for all rows.
No limit is raised and candidate exclusion keeps its default behavior.

The target is 64 optional wrappers around `z`, followed by EOF (success) or a
negative EOF assertion (failure), on empty input. The assertion keeps the target
nullable for conservative FIRST analysis so warming cannot be pruned outright.
The warm transaction is rolled back before the retry. A retry has the specified
number of additional optional wrappers. Resource rows require the sticky original
resource failure and unchanged consumed/matched positions. Ordinary rows check
acceptance and actual target memo hits, including reuse from a shallower call.

A result records the deepest nesting its evaluation reached, replayed results
included. It replays from any depth where that nesting still fits the limits, so
a hit never hides the resource failure an evaluation would report, and a deeper
retry that fits is reused (#1188). Resource failures themselves are never cached.
Java tracks active parser frames (1024). Rust tracks expression nesting (1024) and
rule references (256) separately; neither is part of the memo key. With deferred
diagnostics Rust also reserves the grammar's own expression nesting on a deeper
retry, because the bounded FIRST walk may then evaluate a candidate it excluded.

The baseline accepted `failure_limit` with memo enabled, although OFF hit the
1024-frame guard. Both hosts now return the resource failure. Success rows cover
the equivalent skip path. Tests use an explicit 2 MiB native thread stack to
reach the library guard deterministically, independently of JVM/Rust defaults.

Until 4.0.0 development a deeper retry always missed. Nested rules are retried one
level deeper at every level, so that guard turned a linear parse into an exponential
one: a syntax error inside eight nested TinyExpression `if`s took 10 seconds instead
of 40 ms. Besides the table, both hosts sweep the retry depth across the limit and
require the same resource outcome with memoization off and on, for a plain body, a
FIRST-excluded deep candidate, a result that itself replayed a nested result, and
a deep element followed by a shallow memoized rule.

The complementary `recursion_budget` tests exercise rule-depth and public-entry
limits and optional/choice/recovery propagation. `ResourcePublicationTest` and
Rust `resource_publication` assert the Classic resource-abort cursor, capture,
state, CST/metadata rollback and refusal to reuse the same context. These are
separate runtime checks, not claims that the shared memo fixture covers every
resource boundary. Trace-enabled success replay remains outside this contract.
