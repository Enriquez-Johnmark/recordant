#!/usr/bin/env bash
# Makes the images of the file tools (W3.4, D-190) and of the reader of text
# (W4.1, D-201), which src/tools.rs runs for each file: recordant-tools and
# recordant-reader.
#
# Both are made and tried before either gets its name: when one cannot be made
# or does not work, those that were there stay in use, both of them. Then the
# ones no name points to any more go, of ours alone.
#
# With --tests also the validator of PDF/A that the tests ask about our
# searchable copies (W9.5, D-213), which no server needs.
#
# With --anew everything is made again, with the packages Debian has today
# (Q6, D-258): what was made once and kept gets none of its fixes.
#
# TOOLS_ENGINE says which program makes it: docker (the default), or podman.
set -euo pipefail
cd "$(dirname "$0")/.."

engine="${TOOLS_ENGINE:-docker}"
through=()
if [ "${1:-}" = --anew ]; then through+=(--no-cache); fi
# Behind a proxy, only the build itself goes through it.
for name in http_proxy https_proxy; do
  if [ -n "${!name:-}" ]; then through+=(--network host --build-arg "$name=${!name}"); fi
done
for one in tools reader; do
  "$engine" build "${through[@]}" --label "recordant.image=$one" --tag "recordant-$one:new" "containers/$one"
done

# One small file through each: a note becomes a PDF, its page a picture, and
# the reader reads the note from that. As src/tools.rs starts them.
folder="$(mktemp -d)"
trap 'rm -rf "$folder"' EXIT
chmod 755 "$folder"
try() { # try IMAGE COMMAND: /in/file is what went before, what it says comes after
  local image="$1"
  shift
  "$engine" run --rm --pull never --network none --read-only --cap-drop ALL --security-opt no-new-privileges \
    --user 65534:65534 --env HOME=/tmp --memory 2g --memory-swap 2g --pids-limit 256 \
    --tmpfs /tmp:rw,noexec,nosuid,nodev,mode=1777 \
    --mount "type=bind,source=$folder/file,destination=/in/file,readonly" "recordant-$image:new" sh -c "$*" >"$folder/next"
  chmod 644 "$folder/next" && mv "$folder/next" "$folder/file"
}
printf 'Recordant reads this\n\nJuan dela Cruz, Manila\n\nPaid in full on the fifth of December\n' >"$folder/file"
try tools "cp /in/file /tmp/note.txt && soffice --headless --convert-to pdf --outdir /tmp /tmp/note.txt >&2 && cat /tmp/note.pdf"
try tools "pdftoppm -r 200 -jpeg -singlefile /in/file /tmp/page && cat /tmp/page.jpg"
try reader "mkdir -p /tmp/out && /reader/python/bin/python /reader/read.py picture >&2 && cat /tmp/out/*"
if ! grep -qi 'recordant reads this' "$folder/file"; then
  echo "The new images do not work, so the old ones stay:" >&2
  head -c 500 "$folder/file" >&2
  exit 1
fi

for one in tools reader; do
  "$engine" tag "recordant-$one:new" "recordant-$one:latest"
  "$engine" rmi "recordant-$one:new" >/dev/null
done
"$engine" image prune --force --filter label=recordant.image >/dev/null

if [ "${1:-}" = --tests ]; then
  # veraPDF 1.30, kept in step with tests/support/pdfs.rs.
  "$engine" pull --quiet verapdf/cli@sha256:63368707c56282f201d51c04b6697e0f25ba80fae48a855955cecb31512f2d88
fi
