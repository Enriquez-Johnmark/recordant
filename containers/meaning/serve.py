"""Says what texts mean, in numbers (W14.18, D-246). It answers through a
socket file and can reach nothing else; scripts/meaning.sh starts it.

One line of JSON comes in and one goes out:

    {"texts": ["Monthly rent: ₱45,000.00", ...]}
    {"model": "bge-m3-63e806d9763c", "numbers": ["<base64>", ...]}

The numbers of a text are 1,024 whole ones from -127 to 127, a byte each. How
alike two texts are is the cosine of the angle between theirs. `model` is
another when the numbers cannot be compared with those of before. No texts is
a question too: whether it is there, and with which model. What it cannot
read, it hangs up on. It writes down nothing of what it is asked.
"""

import base64
import hashlib
import json
import os
import pathlib
import socketserver
import threading

import numpy
import onnxruntime
from tokenizers import Tokenizer

MODEL = pathlib.Path("/model")
SOCKET = "/run/meaning/meaning.sock"
# At most so many texts in one question, and so many bytes.
MOST = 32
LONGEST = 1_000_000
# A text is read as far as this, in pieces of words: a Fact is far shorter.
PIECES = 256


class Meanings:
    def __init__(self):
        # It has no network to send anything over, and is not to try.
        onnxruntime.disable_telemetry_events()
        with open(MODEL / "model.onnx", "rb") as file:
            made = hashlib.file_digest(file, "sha256").hexdigest()
        self.name = f"bge-m3-{made[:12]}"
        options = onnxruntime.SessionOptions()
        options.intra_op_num_threads = min(2, os.cpu_count() or 1)
        self.session = onnxruntime.InferenceSession(MODEL / "model.onnx", options, providers=["CPUExecutionProvider"])
        self.tokenizer = Tokenizer.from_file(str(MODEL / "tokenizer.json"))
        self.tokenizer.enable_truncation(PIECES)
        self.tokenizer.no_padding()
        # One text after the other, so that its memory stays the same. A
        # question gets its turn between two of the many a command sends.
        self.turn = threading.Lock()

    def of(self, text):
        # One by itself: with others beside it the scale of the whole numbers
        # is another, and so would its answer be.
        read = self.tokenizer.encode(text)
        given = {
            "input_ids": numpy.array([read.ids], dtype=numpy.int64),
            "attention_mask": numpy.array([read.attention_mask], dtype=numpy.int64),
        }
        with self.turn:
            words = self.session.run(None, given)[0]
        # What the whole text means is in the numbers of its first piece.
        means = words[0, 0]
        whole = numpy.round(means / numpy.abs(means).max() * 127).astype(numpy.int8)
        return base64.b64encode(whole.tobytes()).decode()


class Asked(socketserver.StreamRequestHandler):
    timeout = 10

    def handle(self):
        try:
            texts = json.loads(self.rfile.readline(LONGEST))["texts"]
            if not isinstance(texts, list) or len(texts) > MOST or not all(isinstance(text, str) for text in texts):
                return
        except (OSError, TypeError, ValueError, KeyError):
            return
        said = {"model": MEANINGS.name, "numbers": [MEANINGS.of(text) for text in texts]}
        self.wfile.write(json.dumps(said).encode() + b"\n")


class Server(socketserver.ThreadingUnixStreamServer):
    daemon_threads = True
    request_queue_size = 64


if __name__ == "__main__":
    MEANINGS = Meanings()
    pathlib.Path(SOCKET).unlink(missing_ok=True)
    # Whoever may open the folder around it may ask.
    os.umask(0)
    with Server(SOCKET, Asked) as server:
        server.serve_forever()
