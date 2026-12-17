#!/usr/bin/env bash
set -euo pipefail

# unlaxer-parser MCP server launcher (#1117)
# Runs the Rust `unlaxer serve` (no JVM, no Node). Settings come from the environment, or from an
# optional env file (KEY=VALUE lines) that the systemd unit does not need to know about:
#   PORT          port to listen on                         (default 9228)
#   BIND          IP address literal to listen on           (default 127.0.0.1; production: the host's LAN address
#                 that the volta gateway reaches, e.g. 192.168.1.50)
#   OUTPUT_ROOT   existing directory `generate` may write   (default $HOME/unlaxer-serve/out, created if missing)
#   UNLAXER_BIN   the `unlaxer` executable                  (default $REPO_DIR/rust/target/release/unlaxer)
# Rollback to the Node server: see docs/aot-and-services.md「本番の切り替え」.

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_DIR="$SCRIPT_DIR"

ENV_FILE="${UNLAXER_ENV_FILE:-$REPO_DIR/run.env}"
if [ -r "$ENV_FILE" ]; then
  set -a
  # shellcheck disable=SC1090
  . "$ENV_FILE"
  set +a
fi

PORT="${PORT:-9228}"
BIND="${BIND:-127.0.0.1}"
OUTPUT_ROOT="${OUTPUT_ROOT:-$HOME/unlaxer-serve/out}"
UNLAXER_BIN="${UNLAXER_BIN:-$REPO_DIR/rust/target/release/unlaxer}"

if [ ! -x "$UNLAXER_BIN" ]; then
  echo "run.sh: $UNLAXER_BIN is missing; build it with: cargo build --release --locked -p unlaxer-generator --bin unlaxer" >&2
  exit 1
fi
mkdir -p "$OUTPUT_ROOT"

exec "$UNLAXER_BIN" serve --http "$PORT" --bind "$BIND" --output-root "$OUTPUT_ROOT"
