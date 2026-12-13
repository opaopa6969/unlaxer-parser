#!/usr/bin/env bash
# property-based 差分テスト（PropertyBasedParityTest）に ubnfc を 3 つ目の oracle として加えて回す（#1056）。
#
#   scripts/pbt-ubnfc.sh                                  # CI と同じ seed 1..24
#   scripts/pbt-ubnfc.sh -Dpbt.seed=1000 -Dpbt.grammars=100 -Dpbt.batch=50
#   scripts/pbt-ubnfc.sh -Dpbt.ubnfc.backends=rust        # ubnfc の backend を絞る（既定 rust,java。#1156）
#
# spec-corpus/property-based/ubnfc-pin.env の commit を UBNFC_DIR（既定 target/ubnfc-oracle/ubnfc）へ
# 取得して detached HEAD にし、-Dpbt.ubnfc でテストに渡す。UBNFC_DIR に既存の checkout を指定した
# ときは取得も checkout もしない（テストが HEAD を pin と照合し、違えば止まる）。追加の引数は mvn に渡す。
# 手順と比べる内容は docs/property-based-testing.md の「ubnfc を 3 つ目の oracle にする」。
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
pin="$repo/spec-corpus/property-based/ubnfc-pin.env"
value() { sed -n "s/^$1=//p" "$pin"; }
ubnfc_repo=$(value UBNFC_REPO)
ubnfc_commit=$(value UBNFC_COMMIT)
if ! [[ "$ubnfc_commit" =~ ^[0-9a-f]{40}$ ]]; then
  echo "pbt-ubnfc: $pin の UBNFC_COMMIT は 40 桁の SHA-1 で書く" >&2
  exit 2
fi
if [ -n "${UBNFC_DIR:-}" ]; then
  dir=$(cd "$UBNFC_DIR" && pwd)
else
  dir="$repo/target/ubnfc-oracle/ubnfc"
  if [ ! -d "$dir/.git" ]; then
    mkdir -p "$dir"
    git -C "$dir" init -q
    git -C "$dir" remote add origin "$ubnfc_repo"
  fi
  if [ "$(git -C "$dir" rev-parse -q --verify HEAD || true)" != "$ubnfc_commit" ]; then
    git -C "$dir" fetch -q --depth 1 origin "$ubnfc_commit"
    git -C "$dir" checkout -q --force --detach FETCH_HEAD
  fi
fi
echo "pbt-ubnfc: ubnfc $ubnfc_commit ($dir)" >&2
cd "$repo"
exec mvn -B -pl unlaxer-common,unlaxer-dsl -am test \
  -Dtest='PropertyBasedParityTest#generatedGrammarsAgreeAcrossHostsConfigurationsAndInvariants' \
  -DrustConformance=true -Dsurefire.failIfNoSpecifiedTests=false \
  -Dpbt.ubnfc="$dir" "$@"
