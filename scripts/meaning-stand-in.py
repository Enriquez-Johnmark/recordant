#!/usr/bin/env python3
"""A stand-in for the model that says what texts mean (W14.18), for the large
run (scripts/large-database.sh): it answers through a socket file as
containers/meaning/serve.py does, with as many numbers, which mean nothing.

Usage: scripts/meaning-stand-in.py <socket file>
"""

import base64
import hashlib
import json
import os
import socketserver
import sys


class Asked(socketserver.StreamRequestHandler):
    def handle(self):
        texts = json.loads(self.rfile.readline())["texts"]
        rows = [hashlib.shake_128(text.encode()).digest(1024) for text in texts]
        answer = {"model": "stand-in", "numbers": [base64.b64encode(row).decode() for row in rows]}
        self.wfile.write(json.dumps(answer).encode())


socket = sys.argv[1]
if os.path.exists(socket):
    os.unlink(socket)
with socketserver.ThreadingUnixStreamServer(socket, Asked) as server:
    server.serve_forever()
