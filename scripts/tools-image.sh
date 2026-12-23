#!/usr/bin/env bash
# Makes the image of the file tools (W3.4, D-190), which src/tools.rs runs for
# each file: scripts/tools-image.sh [tag, recordant-tools when not given]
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
"$engine" build "${through[@]}" --tag "${1:-recordant-tools}" containers/tools
