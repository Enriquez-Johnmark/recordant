# The tools that open people's files (W3.4, D-051, D-190): Poppler for PDFs,
# LibreOffice for Office files, libvips for photos and librsvg for drawings,
# and qpdf for a PDF whose password someone gave (W14.7).
# src/tools.rs starts one container of it for each file, with no network,
# nothing it can write but /tmp, and no rights.
#
# None of these is run by the app itself, and none is under the AGPL (D-051).
FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979

RUN apt-get update -q \
 && apt-get install -y -q --no-install-recommends \
      poppler-utils \
      qpdf \
      libvips-tools \
      librsvg2-bin \
      libreoffice-writer-nogui libreoffice-calc-nogui libreoffice-impress-nogui \
      fonts-liberation2 fonts-crosextra-carlito fonts-crosextra-caladea fonts-noto-core \
 && rm -rf /var/lib/apt/lists/*

# Nobody: it owns no file in here.
USER 65534:65534
WORKDIR /tmp
