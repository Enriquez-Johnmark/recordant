#!/usr/bin/env bash
# Makes the images of the file tools (W3.4, D-190) and of the reader of text
# (W4.1, D-201), which src/tools.rs runs for each file: recordant-tools and
# recordant-reader.
#
# TOOLS_ENGINE says which program makes it: docker (the default), or podman.
set -euo pipefail
cd "$(dirname "$0")/.."

engine="${TOOLS_ENGINE:-docker}"
through=()
# Behind a proxy, only the build itself goes through it.
for name in http_proxy https_proxy; do
  if [ -n "${!name:-}" ]; then through+=(--network host --build-arg "$name=${!name}"); fi
done
"$engine" build "${through[@]}" --tag recordant-tools containers/tools
"$engine" build "${through[@]}" --tag recordant-reader containers/reader
