# Reads the text of a page (W4.1, D-201): PaddleOCR's small model, which comes
# inside the package `rapidocr`, so nothing is fetched when it runs.
# src/tools.rs starts one container of it for each file, as it does with the
# image of containers/tools: no network, no rights, nothing to write but /tmp.
#
# None of these is under the AGPL (D-051).
FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979

RUN apt-get update -q \
 && apt-get install -y -q --no-install-recommends python3 python3-venv \
 && rm -rf /var/lib/apt/lists/*

# olefile2.py is for the Python before this one, and nothing loads it.
COPY requirements.txt /reader/
RUN python3 -m venv /reader/python \
 && /reader/python/bin/pip install -q --no-cache-dir --no-compile --require-hashes --only-binary :all: \
      -r /reader/requirements.txt \
 && rm /reader/python/lib/python3*/site-packages/olefile/olefile2.py \
 && /reader/python/bin/python -m compileall -q /reader/python

COPY read.py /reader/

# Nobody: it owns no file in here.
USER 65534:65534
WORKDIR /tmp
