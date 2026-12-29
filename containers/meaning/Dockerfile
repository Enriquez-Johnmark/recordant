# Says what a text means, in numbers (W14.18, D-246): texts that mean the
# same have numbers that are alike. The model itself is not in here: it is
# made once with the stage `make` (scripts/meaning.sh model), and read from a
# folder. Nothing is fetched when this runs, and it has no network.
#
# None of these is under the AGPL (D-051); the model, bge-m3, is under MIT.
FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS run

RUN apt-get update -q \
 && apt-get install -y -q --no-install-recommends python3 python3-venv \
 && rm -rf /var/lib/apt/lists/*

COPY requirements.txt /meaning/
RUN python3 -m venv /meaning/python \
 && /meaning/python/bin/pip install -q --no-cache-dir --no-deps --require-hashes --only-binary :all: \
      -r /meaning/requirements.txt

COPY serve.py /meaning/

# Nobody: it owns no file in here.
USER 65534:65534
WORKDIR /tmp
CMD ["/meaning/python/bin/python", "/meaning/serve.py"]

FROM run AS make
USER root
COPY requirements-make.txt make.py /meaning/
RUN /meaning/python/bin/pip install -q --no-cache-dir --no-deps --require-hashes --only-binary :all: \
      -r /meaning/requirements-make.txt
USER 65534:65534
CMD ["/meaning/python/bin/python", "/meaning/make.py"]

# What is built when nobody says which: the one that serves.
FROM run
