#!/usr/bin/env python3
"""A stand-in for the engine that runs the file tools (W3.4), for the browser
flows on a machine without our containers. Of all tasks it does two. It says of
a signed PDF what `pdfsig` would (W14.9), where only a file of tests/files/ is
as it was signed. And it gives something that begins as a PDF does for a paper
that is split off a scan (W14.4), another for other pages. For everything else
it is an engine without the image, so a file that needs more waits. It checks nothing: a server runs containers.

Usage: TOOLS_ENGINE=scripts/tools-stand-in.py
"""

import hashlib
import pathlib
import re
import sys

given = sys.argv[1:]
split = next((found[1] for found in (re.search("qpdf --empty .* /in/file ([0-9,-]+) ", said) for said in given) if found), None)
if given[:1] == ["run"] and split:
    made = f"%PDF-1.4\n% pages {split}\n".encode() + b"z" * 2000
    sys.stdout.buffer.write(b"%d\n" % len(made) + made)
    sys.exit(0)
if given[:1] != ["run"] or not any("pdfsig" in argument for argument in given):
    sys.exit(125)
mount = next(argument for argument in given if argument.startswith("type=bind,"))
file = pathlib.Path(re.search("source=([^,]*)", mount)[1]).read_bytes()

samples = pathlib.Path(__file__).resolve().parent.parent / "tests/files"
signed = {hashlib.sha256(sample.read_bytes()).digest() for sample in samples.glob("*.pdf")}
verdict = "Signature is Valid." if hashlib.sha256(file).digest() in signed else "Digest Mismatch."

said = "Digital Signature Info of: /in/file\n"
for number, (to, start, length) in enumerate(re.findall(rb"/ByteRange ?\[0 (\d+) (\d+) (\d+)\]", file), 1):
    end = int(start) + int(length)
    said += f"Signature #{number}:\n  - Signed Ranges: [0 - {int(to)}], [{int(start)} - {end}]\n  - Signature Validation: {verdict}\n"
print(f"{len(said)}\n{said}", end="")
