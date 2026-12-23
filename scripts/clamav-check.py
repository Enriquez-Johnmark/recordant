#!/usr/bin/env python3
"""Asks the running virus scanner to load its newest signatures, then checks
that they are at most a week old and that it still finds the test virus and
nothing in a clean file (W3.4, D-110).

Usage: scripts/clamav-check.py [socket]
"""

import datetime
import socket
import struct
import sys
import time

SOCKET = sys.argv[1] if len(sys.argv) > 1 else "/tmp/recordant-clamav/socket/clamd.sock"
# EICAR, which every scanner calls a virus and which does nothing. In pieces,
# or this file would be one.
VIRUS = b"X5O!P%@AP[4\\PZX54(P^)7CC)7}$" + b"EICAR-STANDARD-" + b"ANTIVIRUS-TEST-FILE!$H+H*"


def ask(question: bytes, file: bytes | None = None) -> str:
    with socket.socket(socket.AF_UNIX) as scanner:
        scanner.settimeout(120)
        scanner.connect(SOCKET)
        scanner.sendall(b"z" + question + b"\0")
        if file is not None:
            scanner.sendall(struct.pack(">I", len(file)) + file + struct.pack(">I", 0))
        answer = b""
        while piece := scanner.recv(4096):
            answer += piece
    return answer.rstrip(b"\0").decode()


def age() -> datetime.timedelta:
    made = ask(b"VERSION").split("/", 2)[2]
    made = datetime.datetime.strptime(made, "%a %b %d %H:%M:%S %Y")
    return datetime.datetime.now(datetime.UTC).replace(tzinfo=None) - made


print("before:", ask(b"VERSION"))
ask(b"RELOAD")
for _ in range(60):
    if age() < datetime.timedelta(days=7):
        break
    time.sleep(2)
else:
    sys.exit(f"The signatures are {age().days} days old: the scanner did not load new ones.")
print("now:   ", ask(b"VERSION"))

for file, expected in [(VIRUS, "stream: Eicar-Test-Signature FOUND"), (b"Plain notes", "stream: OK")]:
    answer = ask(b"INSTREAM", file)
    if answer != expected:
        sys.exit(f"Expected {expected!r}, but the scanner said {answer!r}.")
print("It finds the test virus, and nothing in a clean file.")
