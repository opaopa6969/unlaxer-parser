#!/bin/sh
# ビルド時のみ C compiler と JDK headers を使う。実行時の外部コマンドは不要。
set -eu
jdk=$1
output=$2
source_dir=$(CDPATH= cd -- "$(dirname -- "$0")/../unlaxer-dsl/src/main/native" && pwd)
case $(uname -s) in
  Linux) platform=linux; extension=so; shared=-shared ;;
  Darwin) platform=darwin; extension=dylib; shared=-dynamiclib ;;
  *) echo 'disk reader の native build は Linux/macOS に対応しています' >&2; exit 1 ;;
esac
case $(uname -m) in
  x86_64) arch=amd64 ;;
  aarch64|arm64) arch=aarch64 ;;
  *) echo 'disk reader の native build は x86_64/ARM64 に対応しています' >&2; exit 1 ;;
esac
destination="$output/org/unlaxer/dsl/bootstrap/native/$platform-$arch"
mkdir -p "$destination"
"${CC:-cc}" -std=c11 -O2 -Wall -Wextra -Werror -fPIC "$shared" \
  -I"$jdk/include" -I"$jdk/include/$platform" \
  "$source_dir/disk_reader.c" -o "$destination/libunlaxer_disk_reader.$extension"
