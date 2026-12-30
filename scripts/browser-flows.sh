#!/usr/bin/env bash
# Runs the browser flows of tests/browser/ (ROADMAP Q7, D-171), each on a
# fresh database with the demo data, our web server and the scan worker, and
# fails if any of them does. A new *-flow.cjs runs with no change here.
#
# EMPTIES the local database of .env each time. Needs PostgreSQL, psql,
# scripts/storage-server.py running, Python, .env, .env.worker, a built front
# end and a built app.
#
# Usage: scripts/browser-flows.sh            every flow
#        scripts/browser-flows.sh inbox ...  only those
#        FLOWS_DIR=/tmp/x                    where screenshots and logs go
#        BROWSER=firefox                     or webkit; Chromium when not given
#        AFTER_FLOW=command                  run after each flow, before its app stops
#        REAL_TOOLS=1                        with the real virus scanner and file tools (scripts/clamav.sh
#                                            start, scripts/tools-image.sh) and the workers that draw and
#                                            read pages, which the flow whole-way needs (W3.10)
set -euo pipefail
cd "$(dirname "$0")/.."

app=./target/debug/recordant
password="correct horse battery"
staff=ops@recordant.test
out="${FLOWS_DIR:-$(mktemp -d)}"
mkdir -p "$out"

setting() { sed -n "s/^$1=//p" .env | tail -1; }
stop() { echo "browser-flows: $1" >&2; exit 1; }

db="$(setting DATABASE_URL)"
[[ "$db" =~ @(127\.0\.0\.1|localhost)[:/] ]] || stop "DATABASE_URL is not a database on this machine, and these checks empty it"
[[ "$(setting APP_ENV)" == local ]] || stop "APP_ENV is not local, and these checks empty the database"
export DATABASE_URL="$db"
[[ -x "$app" ]] || stop "build the app first: cargo build --locked"
[[ -f public/build/manifest.json ]] || stop "build the front end first: npx vite build"
grep -q '^DATABASE_URL=postgres://recordant_worker:recordant_worker@' .env.worker 2>/dev/null || stop "no .env.worker with the worker's own login (cp .env.worker.example .env.worker)"
[[ ! -e public/hot ]] || stop "stop the Vite development server first: its pages run without our content policy"
listens() { (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null; }
listens 9000 || stop "no S3-compatible server on 127.0.0.1:9000"
if listens 8000; then stop "something already runs on port 8000"; fi

hash="$(node -e "console.log(require('bcryptjs').hashSync(process.argv[1], 10))" "$password")"

# Made-up clients of Google and Microsoft, so that the sign-in page offers
# both (W15.8), and no flow goes to either.
export GOOGLE_CLIENT_ID=flows GOOGLE_CLIENT_SECRET=flows MICROSOFT_CLIENT_ID=flows MICROSOFT_CLIENT_SECRET=flows

# Which programs run, in files: a flow may stop one and start it again
# (processing-flow.cjs), and says so there.
# Our staff can ask to be let in, as in no client's contract yet (W9.1).
export SUPPORT_ACCESS=true
# And pages can be read in Filipino, which waits for a reader (W15.9).
export FILIPINO=true
# And there is AI, which waits for an account (W14.1).
export AI=true
export WEB_PID_FILE="$out/web.pid" WORKER_PID_FILE="$out/worker.pid"
rm -f "$WEB_PID_FILE" "$WORKER_PID_FILE" "$out/read.pid" "$out/pictures.pid" "$out/ai.pid"

# The virus scanner of the flows (W3.3): the real one needs Docker and
# minutes to start, and has its own tests. In a folder of its own, for the
# name of a socket must be short.
sockets="$(mktemp -d)"
scanner=
if [[ -z "${REAL_TOOLS:-}" ]]; then
  export SCANNER_STAND_IN="$sockets/clamd.sock"
  python3 scripts/scanner-stand-in.py "$SCANNER_STAND_IN" > "$out/scanner.log" 2>&1 & scanner=$!
  # And the engine of the file tools, which says of a signed PDF whether it is
  # intact (W14.9): the images of the real ones take minutes to make.
  export TOOLS_STAND_IN="$PWD/scripts/tools-stand-in.py"
fi
# And an AI on this machine, for there is no account and nothing may leave
# (W14.2).
python3 scripts/ai-stand-in.py > "$out/ai-stand-in.log" 2>&1 & ai=$!
# The software of the webhooks flow listens on this machine (W15.2).
export WEBHOOKS_ANYWHERE=true
end() {
  local file program
  for file in "$WEB_PID_FILE" "$WORKER_PID_FILE" "$out/read.pid" "$out/pictures.pid" "$out/ai.pid"; do
    [[ -f "$file" ]] || continue
    program="$(<"$file")"
    kill "$program" 2>/dev/null || true
    # One a flow started is not ours to `wait` for.
    while kill -0 "$program" 2>/dev/null; do wait "$program" 2>/dev/null || sleep 0.1; done
    rm "$file"
  done
}
trap 'end; kill "$ai" 2>/dev/null || true; [[ -z "$scanner" ]] || kill "$scanner" 2>/dev/null || true; rm -rf "$sockets"' EXIT
if [[ -n "$scanner" ]]; then
  for _ in $(seq 40); do [[ ! -S "$SCANNER_STAND_IN" ]] || break; sleep 0.25; done
  [[ -S "$SCANNER_STAND_IN" ]] || stop "the stand-in scanner did not start: $(tail -n 3 "$out/scanner.log")"
fi

for _ in $(seq 40); do [[ ! -s "$out/ai-stand-in.log" ]] || break; sleep 0.25; done
AI_STAND_IN="$(grep -m1 '^http://127' "$out/ai-stand-in.log")" || stop "the stand-in AI did not start: $(tail -n 3 "$out/ai-stand-in.log")"
export AI_STAND_IN

# The accounts a flow starts from: our staff account, and the demo company
# except where the flow is about a console with no company yet.
prepare() {
  "$app" migrate:fresh &&
    psql -q "$db" -v ON_ERROR_STOP=1 -c "ALTER ROLE recordant_worker LOGIN PASSWORD 'recordant_worker'" &&
    { [[ "$1" == console ]] || psql -q "$db" -v ON_ERROR_STOP=1 -v password_hash="$hash" -f scripts/demo-seed.sql; } &&
    "$app" staff:create "$staff" "Maria Santos" &&
    psql -q "$db" -v ON_ERROR_STOP=1 -c "UPDATE users SET password = '$hash', email_verified_at = now() WHERE email = '$staff'"
}

start() {
  export WEB_LOG="$out/$1-web.log" WORKER_LOG="$out/$1-worker.log"
  "$app" serve > "$WEB_LOG" 2>&1 & echo $! > "$WEB_PID_FILE"
  scripts/worker.sh > "$WORKER_LOG" 2>&1 & echo $! > "$WORKER_PID_FILE"
  scripts/worker.sh queue:work --queue=ai >> "$WORKER_LOG" 2>&1 & echo $! > "$out/ai.pid"
  if [[ -n "${REAL_TOOLS:-}" ]]; then
    local queue
    for queue in read pictures; do
      scripts/worker.sh queue:work --queue="$queue,$queue-later" >> "$WORKER_LOG" 2>&1 & echo $! > "$out/$queue.pid"
    done
  fi
  for _ in $(seq 120); do
    if curl -sfo /dev/null http://127.0.0.1:8000/login; then return; fi
    sleep 0.25
  done
  echo "the web server did not start" >&2
  return 1
}

run() {
  # Playwright's own log says how the browser ended, which tells a browser
  # that crashed from a page that failed.
  prepare "$1" && start "$1" && DEBUG=pw:browser DEBUG_FILE="$out/$1-browser.log" \
    timeout --kill-after=10 300 node "tests/browser/$1-flow.cjs" "$out/$1" &&
    ${AFTER_FLOW:-true} "$1"
}

flows=("$@")
if [[ ${#flows[@]} -eq 0 ]]; then
  for file in tests/browser/*-flow.cjs; do flow="${file##*/}"; flows+=("${flow%-flow.cjs}"); done
fi

# Flows that need what only Chromium has: its made-up passkey device.
chromium_only=(passkey)
browser="${BROWSER:-chromium}"
# And one that is about the real tools (W3.10).
real_only=(whole-way)

# Whether every check of a flow passed. One that ends without closing its
# browser was never asked for its errors (tests/browser/support/browser.cjs),
# so it has not passed.
passes() { run "$1" > "$out/$1.log" 2>&1 && grep -q "^ok: no error in the browser's console" "$out/$1.log"; }

# Whether our own programs were refused something by the database. The page may
# look right all the same: a job that is lost shows nothing.
refused() { grep -hm3 "row-level security policy\|permission denied for" "$out/$1-web.log" "$out/$1-worker.log"; }

# What the browser itself did to a page, when a flow failed by that. Firefox
# does not always tell the check that it dropped its first page's files; the
# web server then says that each was given up milliseconds after it was asked.
fault_of() {
  grep -m1 "^browser fault: " "$out/$1.log" && return
  local dropped
  grep -q "^firefox opened no first page: " "$out/$1.log" || return
  dropped="$(grep -cE "^GET +499 +/build/assets/\S+ +[0-9]\.[0-9]ms$" "$out/$1-web.log")" || return
  echo "browser fault: firefox dropped $dropped files of its first page by itself, and only the web server knows"
}

failed=()
for flow in "${flows[@]}"; do
  [[ -f "tests/browser/$flow-flow.cjs" ]] || stop "no flow called $flow"
  if [[ "$browser" != chromium && " ${chromium_only[*]} " == *" $flow "* ]]; then
    echo "left out in $browser: $flow"
    continue
  fi
  if [[ -z "${REAL_TOOLS:-}" && " ${real_only[*]} " == *" $flow "* ]]; then
    echo "left out without REAL_TOOLS=1: $flow"
    continue
  fi
  SECONDS=0
  passed=yes
  passes "$flow" || passed=no
  # Only for a page the browser itself lost, said on the run's own page, and
  # once: a page that ends a browser every time is our fault.
  if [[ "$passed" == no ]] && fault="$(fault_of "$flow")"; then
    echo "::warning title=$flow started again::$fault"
    tail -n 15 "$out/$flow-browser.log" 2>/dev/null | cut -c1-300 || true
    end
    passed=yes
    passes "$flow" || passed=no
  fi
  if refused "$flow"; then
    echo "the database refused our own program something (above)"
    passed=no
  fi
  if [[ "$passed" == yes ]]; then
    echo "ok: $flow (${SECONDS}s)"
  else
    echo "FAILED: $flow (${SECONDS}s)"
    failed+=("$flow")
    tail -n 40 "$out/$flow.log"
    echo "-- the web server's last lines"
    tail -n 15 "$out/$flow-web.log" 2>/dev/null || true
    echo "-- the worker's last lines"
    tail -n 15 "$out/$flow-worker.log" 2>/dev/null || true
    echo "-- the browser's last lines"
    tail -n 15 "$out/$flow-browser.log" 2>/dev/null | cut -c1-300 || true
  fi
  end
done

echo "screenshots and logs in $out"
[[ ${#failed[@]} -eq 0 ]] || stop "${#failed[@]} of ${#flows[@]} failed: ${failed[*]}"
