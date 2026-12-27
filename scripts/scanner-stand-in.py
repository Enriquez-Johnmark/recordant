#!/usr/bin/env python3
"""A stand-in for the virus scanner (W3.3), for the browser flows and for work
on a machine without Docker. It answers as ClamAV does, takes only the test
virus of all scanners (EICAR) for one, and gives up on a file with the words
PACKED-TOO-DEEPLY in it. It protects nobody: a server runs scripts/clamav.sh.

Usage: scripts/scanner-stand-in.py /path/of/clamd.sock
"""

import asyncio
import datetime
import os
import sys

# In pieces, or this file would be one.
VIRUS = b"EICAR-STANDARD-" + b"ANTIVIRUS-TEST-FILE"
TOO_DEEP = b"PACKED-TOO-" + b"DEEPLY"
# Something may lie on the edge of two pieces.
LONGEST = max(len(VIRUS), len(TOO_DEEP))


async def answer(asker: asyncio.StreamReader, reply: asyncio.StreamWriter) -> None:
    try:
        question = await asker.readuntil(b"\0")
        if question == b"zVERSION\0":
            today = datetime.datetime.now(datetime.timezone.utc)
            reply.write(today.strftime("ClamAV stand-in/1/%a %b %d %H:%M:%S %Y\0").encode())
        elif question == b"zINSTREAM\0":
            verdict, last = b"OK", b""
            while length := int.from_bytes(await asker.readexactly(4), "big"):
                last = last[-LONGEST:] + await asker.readexactly(length)
                if VIRUS in last:
                    verdict = b"Eicar-Test-Signature FOUND"
                elif TOO_DEEP in last:
                    verdict = b"Heuristics.Limits.Exceeded.MaxRecursion FOUND"
            reply.write(b"stream: " + verdict + b"\0")
        await reply.drain()
    except (asyncio.IncompleteReadError, ConnectionError):
        pass  # The asker went away, as someone who only looks does.
    finally:
        reply.close()


async def main(socket: str) -> None:
    os.makedirs(os.path.dirname(socket), exist_ok=True)
    if os.path.exists(socket):
        os.unlink(socket)
    server = await asyncio.start_unix_server(answer, socket)
    print(f"The stand-in scanner is ready at {socket}", flush=True)
    async with server:
        await server.serve_forever()


if len(sys.argv) != 2:
    sys.exit(__doc__)
try:
    asyncio.run(main(os.path.abspath(sys.argv[1])))
except KeyboardInterrupt:
    pass
