#!/usr/bin/env bash
# packaged VSIX を、JVM の見えない環境の実際の VS Code に入れて確かめる（#1116）。
#
# 使い方: run.sh <VS Code の展開先> <VSIX> <native の ubnf-language-server> <新しく作る出力先> [台本...]
#   台本: edit（編集操作・Reload Window・終了） crash（VS Code を SIGKILL） missing・plain（起動失敗）。既定は全部。
# HOME・user-data・extensions は毎回作る一時ディレクトリに置き、終わったら消す。普段の VS Code には触らない。
# 画面（DISPLAY。WSLg なら :0、画面なしなら xvfb-run -a）が要る。
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
code=$(realpath "${1:?VS Code の展開先}") vsix=$(realpath "${2:?VSIX}") server=$(realpath "${3:?native server}")
mkdir "${4:?出力先}"; out=$(realpath "$4"); shift 4
[ $# -gt 0 ] || set -- edit crash missing plain
base=$(mktemp -d "${TMPDIR:-/tmp}/ubnf-vscode-check.XXXXXX")
tag=

# この確認が起動したプロセスだけを、環境変数の印か、起動行の user-data の path で見つける。
owned() { python3 -I - "UBNF_CHECK_ID=$base/$tag" "$base/user-$tag" <<'PY'
import os, pathlib, sys
for entry in pathlib.Path('/proc').glob('[0-9]*'):
    try:
        if entry.name != str(os.getpid()) and (sys.argv[1].encode() in (entry / 'environ').read_bytes().split(b'\0')
                or sys.argv[2].encode() in (entry / 'cmdline').read_bytes()): print(entry.name)
    except OSError: pass
PY
}
finish() {
  local left=
  [ -z "$tag" ] || left=$(owned)
  [ -z "$left" ] || kill -9 $left 2>/dev/null || true
  rm -rf "${base:?}"
}
trap finish EXIT

# java のない PATH（/usr/bin から java で始まるものだけを除いた写し）と、JAVA_HOME のない環境。余計な変数は引き継がない。
# exec するので、( ) か & のサブシェルで呼ぶ（$! が VS Code 本体の PID になる）。
# VSCODE_CLI は、VS Code がログインシェルから PATH を取り直さないようにする（bin/code と同じ）。
clean() {
  exec env -i PATH="$base/bin" VSCODE_CLI=1 LANG=C.UTF-8 SHELL=/bin/sh DISPLAY="${DISPLAY:-:0}" ${XAUTHORITY:+XAUTHORITY="$XAUTHORITY"} \
    HOME="$base/home" XDG_RUNTIME_DIR="$base/run" TMPDIR="$base/tmp" DONT_PROMPT_WSL_INSTALL=1 "$@"
}
mkdir -p "$base"/{home,run,tmp,ext,bin}; chmod 700 "$base/run"
find /usr/bin -maxdepth 1 ! -type d ! -name 'java*' -exec ln -s -t "$base/bin" {} +
if (clean sh -c 'command -v java') >/dev/null; then echo 'java が見えるので、JVM のない環境にならない' >&2; exit 2; fi
(clean "$code/bin/code" --user-data-dir "$base/install" --extensions-dir "$base/ext" --install-extension "$vsix") >"$out/install.txt" 2>&1 </dev/null
printf 'not a program\n' >"$base/not-executable"; chmod 644 "$base/not-executable"

failed=0
for tag in "$@"; do
  case $tag in
    edit|crash) rust=$server;;
    missing) rust=$base/missing-server;;
    plain) rust=$base/not-executable;;
    *) echo "知らない台本: $tag" >&2; exit 2;;
  esac
  user=$base/user-$tag work=$base/work-$tag
  mkdir -p "$user/User" "$work"
  cat >"$user/User/settings.json" <<JSON
{"ubnfLsp.server.backend": "rust", "ubnfLsp.server.rustPath": "$rust",
 "telemetry.telemetryLevel": "off", "update.mode": "none", "extensions.autoUpdate": false, "extensions.autoCheckUpdates": false,
 "workbench.startupEditor": "none", "workbench.enableExperiments": false, "chat.disableAIFeatures": true,
 "workbench.secondarySideBar.defaultVisibility": "hidden", "window.restoreWindows": "none", "window.dialogStyle": "custom",
 "editor.minimap.enabled": false, "editor.fontSize": 15, "git.enabled": false}
JSON
  port=$(python3 -I -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
  clean UBNF_CHECK_ID="$base/$tag" UBNF_CHECK_SCENARIO="$tag" UBNF_CHECK_OUT="$out" UBNF_CHECK_WORK="$work" \
    UBNF_CHECK_USER="$user" UBNF_CHECK_PORT="$port" UBNF_CHECK_RUST="$rust" \
    "$code/code" --user-data-dir "$user" --extensions-dir "$base/ext" --password-store=basic \
    --remote-debugging-port="$port" --disable-gpu --disable-updates --skip-welcome --skip-release-notes \
    --disable-workspace-trust --window-size=1280,860 --extensionDevelopmentPath="$here/tester" "$work" \
    </dev/null >"$out/$tag.stdout" 2>&1 &
  main=$!
  # 台本は .done を書いて自分で VS Code を閉じる。crash だけは、ここから本体を SIGKILL する。
  for ((i = 0; i < 180; i++)); do
    kill -0 "$main" 2>/dev/null || break
    if [ "$tag" = crash ] && [ -e "$out/crash.done" ]; then kill -9 "$main"; wait "$main" 2>/dev/null || true; break; fi
    sleep 0.5
  done
  [ "$i" -lt 180 ] || echo "NG   VS Code が 90 秒で終わらない" >>"$out/$tag.log"
  # 閉じた後に、この VS Code が起こしたもの（native server を含む）が 10 秒以内に全部消えること。
  for ((i = 0; i < 20; i++)); do left=$(owned); [ -z "$left" ] && break; sleep 0.5; done
  if [ -z "$left" ]; then
    echo "OK   VS Code が終わった後に、起動したプロセスが残らない" >>"$out/$tag.log"
  else
    { echo "NG   VS Code が終わった後に残ったプロセス:"; ps -o pid,ppid,args -p "$(echo $left | tr ' ' ,)" || true; } >>"$out/$tag.log"
    kill -9 $left 2>/dev/null || true
  fi
  wait "$main" 2>/dev/null || true
  [ -e "$out/$tag.done" ] || echo "NG   台本が最後まで進まなかった" >>"$out/$tag.log"
  echo "== $tag"; cat "$out/$tag.log"
  if grep -q '^NG' "$out/$tag.log"; then failed=1; fi
done
exit $failed
