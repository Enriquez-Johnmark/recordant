#!/usr/bin/env bash
# What a text means, in numbers, for the search of Facts (W14.18, D-246), in a
# container of its own without network.
#
#   scripts/meaning.sh model    make the model, once: fetches 2.3 GB and needs 10 GB of memory
#   scripts/meaning.sh start    start it, and wait until it answers
#   scripts/meaning.sh stop     stop it
#
# MEANING_SOCKET of the app names meaning.sock in MEANING_FOLDER/socket.
# Without it, Facts are found by their words alone. The model is kept in
# MEANING_MODEL: a server can be given that folder's two files as they are.
#
# TOOLS_ENGINE is docker (the default) or podman.
set -euo pipefail
cd "$(dirname "$0")/.."

engine="${TOOLS_ENGINE:-docker}"
folder="${MEANING_FOLDER:-/tmp/recordant-meaning}"
model="${MEANING_MODEL:-$HOME/.cache/recordant-meaning}"
# The model of its publisher, at one fixed state, and what we make of it.
from=https://huggingface.co/BAAI/bge-m3/resolve/5617a9f61b028005a4858fdac845db406aefb181/onnx
pieces=6710678b12670bc442b99edc952c4d996ae309a7020c1fa0096dd245c2faf790
made=63e806d9763c82e8ffb55e32d577a64cacf2a57be1ac0d803f118cf770cb399d
as=(--user 65534:65534 --cap-drop ALL --security-opt no-new-privileges --read-only --network none)

image() {
  local through=()
  # Behind a proxy, only the build itself goes through it.
  for name in http_proxy https_proxy; do
    if [ -n "${!name:-}" ]; then through+=(--network host --build-arg "$name=${!name}"); fi
  done
  "$engine" build --quiet "${through[@]}" "$@" containers/meaning >/dev/null
}
checked() { (cd "$model" && printf '%s  %s\n' "$made" model.onnx "$pieces" tokenizer.json | sha256sum --check --quiet); }

case "${1:-}" in
  model)
    if [ -f "$model/model.onnx" ] && checked; then echo "The model is at $model"; exit; fi
    mkdir -p "$model/in" "$model/out" "$model/work"
    # What is here already is not fetched again.
    for one in model.onnx model.onnx_data tokenizer.json; do
      [ -f "$model/in/$one" ] && continue
      curl -fsSL --retry 3 --output "$model/in/$one.part" "$from/$one"
      mv "$model/in/$one.part" "$model/in/$one"
    done
    (cd "$model/in" && sha256sum --check --quiet <<SUMS
f84251230831afb359ab26d9fd37d5936d4d9bb5d1d5410e66442f630f24435b  model.onnx
1eebfb28493f67bba03ce0ef64bfdc7fc5a3bd9d7493f818bb1d78cd798416b4  model.onnx_data
$pieces  tokenizer.json
SUMS
    )
    # It writes a note of its own beside what it reads.
    chmod a+rx "$model" && chmod a+r "$model/in/"* && chmod 777 "$model/in" "$model/out" "$model/work"
    image --target make --tag recordant-meaning-make
    "$engine" run --rm "${as[@]}" --memory 11g \
      --mount "type=bind,source=$model/work,destination=/tmp" \
      --mount "type=bind,source=$model/in,destination=/in" \
      --mount "type=bind,source=$model/out,destination=/out" recordant-meaning-make
    mv "$model/out/model.onnx" "$model/in/tokenizer.json" "$model/"
    checked
    rm -rf "${model:?}/in" "${model:?}/out" "${model:?}/work"
    echo "The model is at $model" ;;
  start)
    [ -f "$model/model.onnx" ] || { echo "No model yet: scripts/meaning.sh model" >&2; exit 1; }
    checked
    image --tag recordant-meaning
    "$engine" rm --force recordant-meaning >/dev/null 2>&1 || true
    # Only we get into the folder, and the server into the one inside it.
    mkdir -p -m 700 "$folder" && [ -O "$folder" ] && chmod 700 "$folder"
    mkdir -p "$folder/socket" && chmod 777 "$folder/socket"
    rm -f "${folder:?}/socket/meaning.sock"
    "$engine" run --detach --name recordant-meaning --restart unless-stopped "${as[@]}" \
      --memory 2g --memory-swap 2g --pids-limit 256 --tmpfs /tmp \
      --mount "type=bind,source=$model,destination=/model,readonly" \
      --mount "type=bind,source=$folder/socket,destination=/run/meaning" recordant-meaning >/dev/null
    for _ in $(seq 120); do
      if [ -S "$folder/socket/meaning.sock" ]; then echo "It answers at $folder/socket/meaning.sock"; exit; fi
      sleep 1
    done
    "$engine" logs --tail 20 recordant-meaning >&2
    echo "It did not start." >&2
    exit 1 ;;
  stop) "$engine" rm --force recordant-meaning >/dev/null ;;
  *) sed -n '2,8p' "$0" >&2; exit 2 ;;
esac
