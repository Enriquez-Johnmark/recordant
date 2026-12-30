#!/usr/bin/env bash
# Runs the scan worker on this machine as it runs on a server of its own
# (W3.5, D-189): with the settings of .env.worker and nothing of .env, which
# has the web server's secrets. The app reads .env from the folder it is
# started in, so this one starts it elsewhere.
#
# Usage: scripts/worker.sh                      check files as they come
#        scripts/worker.sh queue:work --queue=read,read-later   read their text (W4.1), in a
#        process of its own, so that no file waits for its checks behind a long scan
#        scripts/worker.sh queue:work --queue=pictures,pictures-later   make what is shown of them
#        (W3.6), in another
#        scripts/worker.sh queue:work --queue=ai   ask AI (W14.1), in another
#        scripts/worker.sh production:check --worker   or another command
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
app="${RECORDANT:-$root/target/debug/recordant}"
[[ -f "$root/.env.worker" ]] || { echo "worker: no .env.worker (cp .env.worker.example .env.worker)" >&2; exit 1; }
[[ -x "$app" ]] || { echo "worker: build the app first: cargo build --locked" >&2; exit 1; }
[[ $# -gt 0 ]] || set -- queue:work --queue=scan,scan-later
# The browser flows have a scanner of their own (scripts/scanner-stand-in.py),
# an engine for the file tools (scripts/tools-stand-in.py), and an AI that is
# on this machine (scripts/ai-stand-in.py).
exec env -i PATH="$PATH" HOME="$HOME" SCANNER_STAND_IN="${SCANNER_STAND_IN:-}" TOOLS_STAND_IN="${TOOLS_STAND_IN:-}" AI_STAND_IN="${AI_STAND_IN:-}" bash -c \
  'set -a; . "$1"; if [ -n "$SCANNER_STAND_IN" ]; then ANTIVIRUS_SOCKET="$SCANNER_STAND_IN"; fi; if [ -n "$TOOLS_STAND_IN" ]; then TOOLS_ENGINE="$TOOLS_STAND_IN"; fi; if [ -n "$AI_STAND_IN" ]; then AI=true AI_URL="$AI_STAND_IN" AI_KEY=stand-in AI_MODEL=stand-in AI_PRICE_IN=1 AI_PRICE_OUT=5; fi; set +a; cd /; app="$2"; shift 2; exec "$app" "$@"' worker "$root/.env.worker" "$app" "$@"
