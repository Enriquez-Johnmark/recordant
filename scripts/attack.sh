#!/usr/bin/env bash
# OWASP ZAP against our own running app (ROADMAP Q6, D-178). The browser
# flows run through it, so it sees every page and form they use, signed in as
# the people in them, and reads every answer for faults. With --attack it
# also sends each request again with attacks in it, right after the flow it
# came from. Fails on any finding that scripts/attack/zap.py does not accept,
# and on any error of the app's own.
#
# Only ever against 127.0.0.1. Needs what scripts/browser-flows.sh needs, and
# EMPTIES the local database as that does; ZAP itself in $ZAP_HOME, and Java.
#
# Usage: scripts/attack.sh                        every flow, no attacks
#        scripts/attack.sh --attack               every flow, with them
#        scripts/attack.sh --attack --part 2/3    the second of three shares
#        scripts/attack.sh --attack contacts ...  only those
#        FLOWS_DIR=/tmp/x                         where logs go
set -euo pipefail
cd "$(dirname "$0")/.."

stop() { echo "attack: $1" >&2; exit 1; }
[[ -x "${ZAP_HOME:-}/zap.sh" ]] || stop "ZAP_HOME is not a folder with zap.sh"
attack="" part=1 parts=1
while [[ "${1:-}" == --* ]]; do
  case "$1" in
    --attack) attack=yes; shift ;;
    --part)
      [[ "${2:-}" =~ ^([1-9][0-9]*)/([1-9][0-9]*)$ ]] || stop "--part takes a share, such as 2/3"
      part="${BASH_REMATCH[1]}" parts="${BASH_REMATCH[2]}"
      ((part <= parts)) || stop "there is no part $2"
      shift 2 ;;
    *) stop "no option $1" ;;
  esac
done
flows=("$@")
if [[ ${#flows[@]} -eq 0 ]]; then
  at=0
  for file in tests/browser/*-flow.cjs; do
    flow="${file##*/}"
    if ((at++ % parts == part - 1)); then flows+=("${flow%-flow.cjs}"); fi
  done
fi

work="$(mktemp -d)"
export FLOWS_DIR="${FLOWS_DIR:-$work/flows}" ZAP_PROXY=http://127.0.0.1:8090
mkdir -p "$FLOWS_DIR"
rm -f "$FLOWS_DIR/found.jsonl"
# It keeps every request in memory for as long as it may, and one form with
# many fields is attacked tens of thousands of times: by itself it takes a
# quarter of the machine's memory, which was too little. More than this leaves
# too little for all that runs beside it on GitHub's machine of 16 GB.
"$ZAP_HOME/zap.sh" -Xmx6g -daemon -silent -host 127.0.0.1 -port 8090 -dir "$work/zap" \
  -config api.disablekey=true > "$FLOWS_DIR/zap.log" 2>&1 & zap=$!
trap 'kill "$zap" 2>/dev/null || true; wait "$zap" 2>/dev/null || true; rm -rf "$work/zap"' EXIT

python3 scripts/attack/zap.py wait
if [[ -n "$attack" ]]; then export AFTER_FLOW="python3 scripts/attack/zap.py attack"; fi
failed=""
NODE_OPTIONS="--require $PWD/scripts/attack/through-zap.cjs" scripts/browser-flows.sh "${flows[@]}" || failed=yes
grep -h "answers, .* error of the app's own" "$FLOWS_DIR"/*.log || true
python3 scripts/attack/zap.py report || failed=yes
[[ -z "$failed" ]] || stop "failed; the logs are in $FLOWS_DIR"
