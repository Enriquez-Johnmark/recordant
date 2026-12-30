#!/usr/bin/env bash
# Makes the images of the file tools (W3.4, D-190) and of the reader of text
# (W4.1, D-201), which src/tools.rs runs for each file: recordant-tools and
# recordant-reader.
#
# With --tests also the validator of PDF/A that the tests ask about our
# searchable copies (W9.5, D-213), which no server needs.
#
# With --anew everything is made again, with the packages Debian has today
# (Q6, D-258): what was made once and kept gets none of its fixes. The images
# there are stay in use until the new ones are done.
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
"$engine" build "${through[@]}" --tag recordant-tools containers/tools
"$engine" build "${through[@]}" --tag recordant-reader containers/reader

if [ "${1:-}" = --tests ]; then
  # veraPDF 1.30, kept in step with tests/support/pdfs.rs.
  "$engine" pull --quiet verapdf/cli@sha256:63368707c56282f201d51c04b6697e0f25ba80fae48a855955cecb31512f2d88
fi
