#!/usr/bin/env bash
# #1143: push 前の検査一式。CI（1 回 1 時間半）でだけ落ちていた所を、手元で先に見る。
#
# 変更したファイル（--base からの差分と、まだ commit していない変更）から関係する検査を選んで流す。
# 使い方は AGENTS.md の「push 前の検査（preflight）」。`scripts/ci/preflight.sh --help` でも出る。
set -uo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)
WORKFLOW=$ROOT/.github/workflows/maven.yml
ALL_CHECKS=(chrome-flags ledger workflow rust jdk17 cli-fixtures authoring vsix java-tests evidence)

usage() {
  cat <<'EOF'
使い方: scripts/ci/preflight.sh [オプション]

  --base REF     変更の比べ先（既定: origin/master との merge-base）
  --all          変更に関わらず全部の検査を流す
  --only A,B     この検査だけを流す（変更に関わらず）
  --skip A,B     この検査を流さない
  --list         選んだ検査と理由を出すだけで、流さない
  --java-tests A,B  この Java のテスト（単純クラス名）を -DrustConformance=true で流す（java-tests の検査）。
                 そのあとの evidence が、できた証跡で maven.yml の Require の step を確かめる
  --fail-fast    最初の失敗で止める（既定は全部流して最後にまとめる）
  -h, --help     これを出す

検査:
  chrome-flags  Chrome 系の起動（playwright・VS Code）が --password-store=basic を付けているか
  ledger        既知差台帳（parity-ledger）と Java API 対応表の確認
  workflow      CI の workflow の決まりと、必須テストの契約の配線（scripts/tests）
  rust          cargo fmt --check / clippy -D warnings / cargo test（CI と同じ toolchain）
  jdk17         -jdk17 の module を JDK 17 で compile（test も含む）
  cli-fixtures  CLI の固定値（spec-corpus/cli-stderr.json・cli-locale-paths.json）を Java と Rust の実 CLI で比べる
  authoring     UBNF authoring server の Java / native の protocol 検査（java-final-classes.txt など）
  vsix          ubnf-vscode の build、ヘルプの Chromium 検査、VSIX の Java / native 両 backend の smoke
  java-tests    --java-tests で指定したテスト（unlaxer-common・unlaxer-dsl）を流し、報告に skip がないか確かめる
  evidence      maven.yml の「Require ...」の証跡の検査を、手元にある証跡で流す

環境変数:
  PREFLIGHT_OUT              ログ・Maven の作業用リポジトリ・一時ファイルの置き場（既定: <repo>/target/preflight）
  PREFLIGHT_CARGO_TARGET_DIR Rust の出力の置き場（既定: $CARGO_TARGET_DIR、無ければ rust/target）。
                             rust/target と違う場所なら、rust/target をそこへの symlink にして、
                             検査の間は CARGO_TARGET_DIR を外す（Java のテストは rust/target/debug を直に呼び、
                             生成した playground の project は自分の target に wasm を出すため）
  PREFLIGHT_RUST_TOOLCHAIN   Rust の toolchain（既定: maven.yml の RUSTUP_TOOLCHAIN）
  PREFLIGHT_JAVA17_HOME      JDK 17 の場所（既定: sdkman・/usr/lib/jvm から探す）
  PREFLIGHT_NICE             重い検査の nice の値（既定: 10）
  CARGO_BUILD_JOBS など      そのまま cargo / mvn に渡る
EOF
}

base=
mode=changed
only=
skip=
list_only=false
fail_fast=false
java_tests=
while [ $# -gt 0 ]; do
  case "$1" in
    --base) base=${2:?--base には REF が要る}; shift 2;;
    --all) mode=all; shift;;
    --only) only=${2:?--only には検査の名前が要る}; mode=only; shift 2;;
    --skip) skip=${2:?--skip には検査の名前が要る}; shift 2;;
    --list) list_only=true; shift;;
    --java-tests) java_tests=${2:?--java-tests にはクラス名が要る}; shift 2;;
    --fail-fast) fail_fast=true; shift;;
    -h|--help) usage; exit 0;;
    *) echo "知らない引数: $1（--help を見る）" >&2; exit 2;;
  esac
done

known() { local name; for name in "${ALL_CHECKS[@]}"; do [ "$name" = "$1" ] && return 0; done; return 1; }
for name in ${only//,/ } ${skip//,/ }; do
  known "$name" || { echo "知らない検査: $name（${ALL_CHECKS[*]}）" >&2; exit 2; }
done

cd "$ROOT" || exit 2

# ---- 変更したファイル -----------------------------------------------------------------------
changed_files() {
  local ref=${base:-origin/master} fork
  if ! fork=$(git merge-base "$ref" HEAD 2>/dev/null); then
    echo "比べ先 $ref が見つからない: 全部の検査を流す（--base で直せる）" >&2
    return 1
  fi
  {
    git diff --name-only "$fork" HEAD
    git diff --name-only HEAD
    git ls-files --others --exclude-standard
  } | sort -u
}

# 検査ごとの「関係するファイル」（bash の case の pattern。| で区切る）。
# 空でないものは、変更のどれかが当たると選ぶ。chrome-flags・ledger・workflow・evidence は軽いので毎回流す。
declare -A TRIGGERS=(
  [rust]='rust/*|spec-corpus/*|conformance/*'
  [jdk17]='pom.xml|*/pom.xml|unlaxer-common/src/*|unlaxer-dsl/src/*|unlaxer-common-jdk17/*|unlaxer-dsl-jdk17/*|rust/unlaxer-runtime/src/*'
  [cli-fixtures]='spec-corpus/cli-*|scripts/cli_*.py|scripts/ubnf_*.py|scripts/java_tmp.py|unlaxer-dsl/src/main/*|unlaxer-common/src/main/*|rust/unlaxer-generator/*|rust/unlaxer-ubnf/*|rust/unlaxer-runtime/*|unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/CliStderrConformanceTest.java|unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/RustUbnfFrontendConformanceTest.java'
  [authoring]='rust/unlaxer-generator/src/validation/*|rust/unlaxer-ubnf-lsp/*|rust/unlaxer-ubnf/*|rust/unlaxer-lsp/*|rust/unlaxer-protocol/*|unlaxer-dsl/ubnf-vscode/src/*|unlaxer-dsl/ubnf-vscode/pom.xml|unlaxer-dsl/src/main/*|unlaxer-common/src/main/*|scripts/ubnf_authoring*|scripts/check-ubnf-authoring-lsp.py|scripts/check-disk-reader*|scripts/generate-lsp4j-dto-schema.py|.github/optin-test-contracts.json'
  [vsix]='unlaxer-dsl/ubnf-vscode/*|rust/unlaxer-ubnf-lsp/*|rust/unlaxer-ubnf/*|unlaxer-dsl/src/main/*|unlaxer-common/src/main/*'
)

declare -A REASON=()
select_checks() {
  local name files file
  if [ "$mode" = only ]; then
    for name in ${only//,/ }; do REASON[$name]='--only'; done
    return
  fi
  if [ "$mode" = all ] || ! files=$(changed_files); then
    for name in "${ALL_CHECKS[@]}"; do REASON[$name]='--all'; done
    return
  fi
  for name in chrome-flags ledger workflow evidence; do REASON[$name]='毎回'; done
  for name in "${!TRIGGERS[@]}"; do
    while IFS= read -r file; do
      [ -n "$file" ] || continue
      # shellcheck disable=SC2254
      if eval "case \"\$file\" in ${TRIGGERS[$name]}) true;; *) false;; esac"; then
        REASON[$name]="変更: $file"
        break
      fi
    done <<< "$files"
  done
}
select_checks
if [ -n "$java_tests" ]; then REASON[java-tests]="--java-tests $java_tests"; else unset 'REASON[java-tests]'; fi
for name in ${skip//,/ }; do unset 'REASON[$name]'; done

selected=()
for name in "${ALL_CHECKS[@]}"; do
  [ -n "${REASON[$name]:-}" ] && selected+=("$name")
done
echo "== preflight: 流す検査 =="
for name in "${ALL_CHECKS[@]}"; do
  printf '  %-13s %s\n' "$name" "${REASON[$name]:-（流さない）}"
done
$list_only && exit 0

# ---- 置き場と道具 -------------------------------------------------------------------------
OUT=${PREFLIGHT_OUT:-$ROOT/target/preflight}
mkdir -p "$OUT/logs" "$OUT/tmp" || exit 2
OUT=$(cd "$OUT" && pwd -P)
NICE=(nice -n "${PREFLIGHT_NICE:-10}")
# CI と同じく、テストの JVM と子のプロセスの一時ファイルを job 専用の場所に置く（#1045）。
export TMPDIR=$OUT/tmp TMP=$OUT/tmp TEMP=$OUT/tmp
export MAVEN_OPTS="${MAVEN_OPTS:+$MAVEN_OPTS }-Djava.io.tmpdir=$TMPDIR -Dunlaxer.test.tmpdir=$TMPDIR -DadditionalJOption=-J-Djava.io.tmpdir=$TMPDIR"
# CI の job-local Maven repository（#718）と同じく、install は作業用のリポジトリにだけ書く。
# ~/.m2 は読むだけの tail にする。
MAVEN_REPO=$OUT/m2/repository
mkdir -p "$MAVEN_REPO"
MVN=(mvn -B "-Dmaven.repo.local=$MAVEN_REPO")
[ -d "$HOME/.m2/repository" ] && MVN+=("-Dmaven.repo.local.tail=$HOME/.m2/repository")

needs_rust() { case " ${selected[*]} " in *" rust "*|*" jdk17 "*|*" cli-fixtures "*|*" authoring "*|*" vsix "*|*" java-tests "*) return 0;; esac; return 1; }

setup_rust() {
  local toolchain=${PREFLIGHT_RUST_TOOLCHAIN:-}
  if [ -z "$toolchain" ]; then
    toolchain=$(sed -n "s/^ *RUSTUP_TOOLCHAIN: *'\([^']*\)'.*/\1/p" "$WORKFLOW" | head -1)
  fi
  if ! rustup run "$toolchain" rustc --version >/dev/null 2>&1; then
    echo "Rust $toolchain（CI と同じ版）が入っていない。次で入れる:" >&2
    echo "  rustup toolchain install $toolchain --profile minimal --component rustfmt --component clippy --target wasm32-unknown-unknown" >&2
    return 1
  fi
  export RUSTUP_TOOLCHAIN=$toolchain
  local target=${PREFLIGHT_CARGO_TARGET_DIR:-${CARGO_TARGET_DIR:-$ROOT/rust/target}}
  mkdir -p "$target" || return 1
  target=$(cd "$target" && pwd -P)
  local link=$ROOT/rust/target
  if [ "$target" != "$link" ]; then
    if [ -L "$link" ]; then
      if [ "$(readlink -f "$link")" != "$target" ]; then
        echo "rust/target は別の場所 $(readlink -f "$link") への symlink。消すか PREFLIGHT_CARGO_TARGET_DIR をそこに合わせる" >&2
        return 1
      fi
    elif [ -e "$link" ]; then
      echo "rust/target が実の directory のまま、Rust の出力を $target に置こうとしている。" >&2
      echo "Java のテストは rust/target/debug を直に呼ぶので、古い実行ファイルを試してしまう。" >&2
      echo "rust/target を消すか移すか、PREFLIGHT_CARGO_TARGET_DIR=$link にする" >&2
      return 1
    else
      ln -s "$target" "$link" || return 1
      echo "rust/target -> $target（symlink を作った）"
    fi
  fi
  # rust/ の workspace は rust/target（= 上の場所）に出す。CARGO_TARGET_DIR は外す: 入れたままだと、
  # テストや VSIX が生成する playground の project の wasm まで別の場所に出て、見つからなくなる（CI と同じにする）。
  unset CARGO_TARGET_DIR
  RUST_TARGET=$target
  echo "Rust: $(rustup run "$toolchain" rustc --version)・出力 $RUST_TARGET（rust/target）"
}

find_java17() {
  local candidate
  for candidate in ${PREFLIGHT_JAVA17_HOME:-} "$HOME"/.sdkman/candidates/java/17* /usr/lib/jvm/java-17-* /usr/lib/jvm/*17*; do
    [ -x "$candidate/bin/javac" ] || continue
    if "$candidate/bin/java" -version 2>&1 | head -1 | grep -q '"17[."]'; then
      echo "$candidate"
      return 0
    fi
  done
  return 1
}

# ---- 検査 ---------------------------------------------------------------------------------
check_chrome_flags() { python3 scripts/ci/preflight_checks.py chrome-flags; }

check_ledger() {
  python3 scripts/check-parity-ledger.py &&
  python3 scripts/run-required-unittests.py scripts.tests.test_parity_ledger &&
  python3 scripts/check-java-api-parity.py &&
  python3 scripts/run-required-unittests.py scripts.tests.test_java_api_parity
}

check_workflow() {
  python3 scripts/run-required-unittests.py scripts.tests.test_ci_workflows \
    scripts.tests.test_verify_optin_tests scripts.tests.test_required_unittests \
    scripts.tests.test_process_waits
}

check_rust() {
  "${NICE[@]}" cargo fmt --all --manifest-path rust/Cargo.toml --check &&
  "${NICE[@]}" cargo clippy --locked --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings &&
  "${NICE[@]}" cargo test --locked --manifest-path rust/Cargo.toml
}

check_jdk17() {
  local java17
  java17=$(find_java17) || { echo 'JDK 17 が見つからない（PREFLIGHT_JAVA17_HOME で指定する）'; return 1; }
  echo "JDK 17: $java17"
  # CI の build-jdk17 job と同じ module を、JDK 17 の javac で compile する（test も含む）。
  JAVA_HOME=$java17 PATH=$java17/bin:$PATH "${NICE[@]}" "${MVN[@]}" \
    -pl unlaxer-common-jdk17,unlaxer-dsl-jdk17 -am test-compile -Dgpg.skip=true
}

# 指定したテストの古い報告を消してから流し、報告そのものを確かめる（assumption の skip を見逃さない）。
# 報告は unlaxer-common・unlaxer-dsl の両方から探す（クラスがどちらの module にあってもよい）。
run_required_tests() {
  local classes=$1 name module
  shift
  for name in ${classes//,/ }; do
    for module in unlaxer-common unlaxer-dsl; do
      rm -f "$module/target/surefire-reports/TEST-"*".$name.xml"
    done
  done
  "${NICE[@]}" "${MVN[@]}" -pl unlaxer-common,unlaxer-dsl -am test "$@" -Dtest="$classes" \
    -DrustConformance=true -Dsurefire.failIfNoSpecifiedTests=false &&
  python3 scripts/ci/preflight_checks.py surefire --classes "$classes" \
    --reports unlaxer-common/target/surefire-reports --reports unlaxer-dsl/target/surefire-reports
}

check_cli_fixtures() {
  # cli-stderr.json は RustUbnfFrontendConformanceTest も読む。どちらも両 CLI の実プロセスで比べる。
  run_required_tests CliStderrConformanceTest,RustUbnfFrontendConformanceTest
}

installed=false
install_parser() {
  $installed && return 0
  # CI の vsix job の「Install unlaxer to local repo」。作業用のリポジトリにだけ入る。
  "${NICE[@]}" "${MVN[@]}" -pl .,unlaxer-common,unlaxer-dsl install -DskipTests -Dgpg.skip=true && installed=true
}

check_authoring() {
  install_parser &&
  python3 scripts/run-required-unittests.py scripts.tests.test_ubnf_authoring_lsp scripts.tests.test_lsp4j_dto_schema &&
  python3 scripts/verify-optin-tests.py ubnf-authoring --prepare &&
  "${NICE[@]}" "${MVN[@]}" -pl unlaxer-dsl/ubnf-vscode test \
    -Dtest=UbnfAuthoringProtocolConformanceTest,DiskReaderProtocolConformanceTest \
    -DrustConformance=true -Dsurefire.failIfNoSpecifiedTests=false &&
  python3 scripts/verify-optin-tests.py ubnf-authoring
}

check_vsix() {
  if ! command -v xvfb-run >/dev/null; then echo 'xvfb-run が要る（VS Code を画面なしで起こす）'; return 1; fi
  if ! rustup target list --installed --toolchain "$RUSTUP_TOOLCHAIN" | grep -qx wasm32-unknown-unknown; then
    echo "wasm32-unknown-unknown が要る: rustup target add --toolchain $RUSTUP_TOOLCHAIN wasm32-unknown-unknown"
    return 1
  fi
  install_parser &&
  "${NICE[@]}" "${MVN[@]}" -pl unlaxer-dsl/ubnf-vscode verify -Dgpg.skip=true &&
  (cd unlaxer-dsl/ubnf-vscode && "${NICE[@]}" npm run test:help) &&
  "${NICE[@]}" cargo build --locked --manifest-path rust/Cargo.toml -p unlaxer-ubnf-lsp --bin ubnf-language-server &&
  (cd unlaxer-dsl/ubnf-vscode && "${NICE[@]}" xvfb-run -a npm run test:vsix) &&
  (cd unlaxer-dsl/ubnf-vscode && UBNF_TEST_BACKEND=rust UBNF_TEST_RUST_PATH=$RUST_TARGET/debug/ubnf-language-server \
    "${NICE[@]}" xvfb-run -a npm run test:vsix)
}

check_java_tests() { run_required_tests "$java_tests"; }

check_evidence() { python3 scripts/ci/preflight_checks.py evidence; }

# ---- 流す ---------------------------------------------------------------------------------
if needs_rust && ! setup_rust; then
  echo '== preflight: Rust の用意ができないので止める ==' >&2
  exit 1
fi

declare -A RESULT=()
declare -A SECONDS_TAKEN=()
failed=0
for name in "${selected[@]}"; do
  log=$OUT/logs/$name.log
  echo "== $name（ログ: $log）"
  start=$SECONDS
  "check_${name//-/_}" > "$log" 2>&1
  status=$?
  SECONDS_TAKEN[$name]=$((SECONDS - start))
  if [ "$status" -eq 0 ]; then
    RESULT[$name]=ok
    tail -n 3 "$log" | sed 's/^/   /'
  else
    RESULT[$name]=FAIL
    failed=1
    echo "   失敗（終了コード $status）。ログの終わり:"
    tail -n 30 "$log" | cut -c1-240 | sed 's/^/   | /'
    $fail_fast && break
  fi
done

echo "== preflight: 結果 =="
for name in "${selected[@]}"; do
  printf '  %-13s %-4s %ss\n' "$name" "${RESULT[$name]:-（流さず）}" "${SECONDS_TAKEN[$name]:--}"
done
echo "ログ: $OUT/logs"
exit $failed
