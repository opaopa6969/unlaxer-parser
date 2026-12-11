## Java / Rust の機能対称性

- 機能追加・不具合修正は、原則としてJava版とRust版の両方へ実装する。APIの表現は各言語に合わせてよいが、対応する言語機能・観測可能な振る舞いを揃える。
- 共通の入力・期待値・ソース位置・失敗条件で比較し、片側だけのテスト成功を両方の完了根拠にしない。
- 言語固有の制約や段階的実装による差は、対応表・issue・受け入れ条件に明記する。片側が未対応のまま共通機能を完了扱いにしない。
- 新しい機能提案をissue化するときも、Java / Rust双方の実装と検証を受け入れ条件に含める。
- `RustUbnfFrontendConformanceTest` など `-DrustConformance=true` を要するテストは、**素の `mvn test` では skip され CI でしか検証されない**。
  frontend の受理/拒否や UBNFMapper の挙動を変えたら、ローカルでも `rustc`（`rustup` で導入）を用意して
  `mvn -pl unlaxer-common,unlaxer-dsl -am test -Dtest=RustUbnfFrontendConformanceTest -DrustConformance=true` を実行する。
  skip された場合は surefire の標準出力に `[assumption] ...` として理由が出る。

## push 前の検査（preflight）

CI は 1 回 1 時間半かかり、手元で通った変更が CI でだけ落ちることが続いた（JDK 17 の言語水準、VSIX のビルド、
`java-final-classes.txt`、証跡の行数など）。push の前に `scripts/ci/preflight.sh` を流す（#1143）。

- 既定では `origin/master` との merge-base からの差分と、まだ commit していない変更から、関係する検査だけを選ぶ。
  `--list` で選んだ検査と理由を出すだけにできる。`--all` で全部、`--only rust,jdk17` で指定したものだけ、
  `--skip vsix` で外す。`--base REF` で比べ先を変える。`--help` に検査と環境変数の一覧がある。
- 検査: `chrome-flags`・`ledger`（台帳と Java API 対応表）・`workflow`（CI の決まりと必須テストの契約）・
  `evidence`（maven.yml の `Require ...` の証跡）は軽いので毎回流す。`rust`（fmt / clippy / test を
  CI と同じ toolchain で）・`jdk17`（-jdk17 の module を JDK 17 で compile）・`cli-fixtures`
  （`spec-corpus/cli-stderr.json`・`cli-locale-paths.json` を両 CLI で比べる）・`authoring`（UBNF authoring
  server の Java / native の protocol 検査）・`vsix`（ubnf-vscode の build・ヘルプの Chromium 検査・
  VSIX の Java / native 両 backend の smoke）は、関係するファイルを変えたときだけ流す。
- 失敗しても最後まで流し、結果の表とログの場所（既定 `target/preflight/logs`）を出す。終了コードは 1 つでも失敗なら 1。
- `evidence` は、手元にある証跡だけで maven.yml の `Require ...` の step を行ごとに流す（未生成の証跡を読む行は
  外す）。`--java-tests NestedTypeofConformanceTest,MemoScalingConformanceTest` のように変えた機能のテストを
  指定すると、`-DrustConformance=true` で流して surefire の報告に skip・失敗・ゼロ件がないことを確かめ、
  その証跡で `evidence` が行数などを確かめる。古い証跡も読むので、疑わしいときはその module の `target/` を消して流し直す。
- 置き場は環境変数で変えられる: `PREFLIGHT_OUT`（ログ・作業用の Maven リポジトリ・一時ファイル。既定
  `target/preflight`）、`PREFLIGHT_CARGO_TARGET_DIR`（Rust の出力。既定は `$CARGO_TARGET_DIR`、無ければ
  `rust/target`）。Java のテストは `rust/target/debug` を直に呼ぶので、Rust の出力が別の場所なら
  `rust/target` をそこへの symlink にし、検査の間は `CARGO_TARGET_DIR` を外す（入れたままだと、生成した
  playground の project の wasm まで別の場所に出て見つからない）。`rust/target` が実の directory のときは止まる。
  ほかに `PREFLIGHT_RUST_TOOLCHAIN`（既定は maven.yml の版）、`PREFLIGHT_JAVA17_HOME`、`PREFLIGHT_NICE`（既定 10）。
- install は CI の job-local Maven repository（#718）と同じく作業用のリポジトリにだけ書き、`~/.m2` は読むだけにする。
- Chrome 系（playwright の Chromium・VS Code）の起動には `--password-store=basic` を付ける
  （keyring の解錠の画面を出さないため）。`chrome-flags` が、追跡しているスクリプトの起動をすべて確かめる。
- Rust の toolchain・JDK 17・`xvfb-run`・`wasm32-unknown-unknown` が無いときは、入れ方を出して失敗にする
  （ネットワークからは自分で入れない）。VSIX の smoke は初回に VS Code を `.vscode-test/` へ取りに行く。

## DGE — Dialogue-driven Gap Extraction

When the user says "DGE", "run DGE", "DGE して", "壁打ち", "find gaps", "brainstorm":

1. Read `dge/method.md` for the full methodology
2. Read `dge/characters/index.md` (ja) or `dge/characters/index.en.md` (en) for character list
3. Read `dge/flows/*.yaml` for available session structures
4. Auto-collect project context: README.md, docs/, directory structure, package.json/go.mod, recent git log
5. Select characters based on theme (fixed: simplification + assumption-questioning, variable: theme specialists)
6. Generate dialogue where characters argue about the design, marking gaps with `→ Gap found:`
7. Each character must respond to others' points (agree/disagree/defer)
8. Output a Gap list with Category + Severity
9. Save to `dge/sessions/`
10. Show numbered next-action choices

When the user says just "DGE" without a theme, show the toolkit overview from `dge/method.md` TL;DR section.

Session structures (auto-selected from keywords):
- "review"/"査読" → tribunal (independent eval → rebuttal → synthesis)
- "attack"/"攻撃" → wargame (attack plan → defense → judge)
- "pitch"/"ピッチ" → pitch (pitch → Q&A → investment decision)
- "diagnose"/"診断" → consult (specialist consults → synthesis)
- "incident"/"振り返り" → investigation (timeline → testimony → root cause)
- default → roundtable (free discussion)

Details: `dge/method.md`, `dge/characters/`, `dge/flows/`
