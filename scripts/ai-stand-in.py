#!/usr/bin/env python3
"""A stand-in for the AI's API (W14.2, W14.14, D-262, D-263), for the browser flows and for
trying AI help on this machine: no account, no key, and nothing leaves. It
reads the pages it is sent with a few patterns, where the real one reads them,
so what it finds says nothing about how well the real one does.

It prints its address, on a port of its own, and answers until it is stopped.

Usage: scripts/ai-stand-in.py
       AI_STAND_IN=http://127.0.0.1:<port> scripts/worker.sh queue:work --queue=ai
"""

import http.server
import json
import re

MONTHS = "January February March April May June July August September October November December".split()
DAY = re.compile(rf"({'|'.join(MONTHS)}) (\d{{1,2}}), (\d{{4}})")


def details(pages):
    """The first of each on the pages, with the words that say it."""
    found = {}

    def say(what, page, words, value="", currency=""):
        found.setdefault(what, {"what": what, "page": page, "words": words, "value": value, "currency": currency})

    for page in pages:
        number, text = page["page"], page["text"]
        if day := DAY.search(text):
            month, date, year = day.groups()
            say("document_date", number, day[0], f"{year}-{MONTHS.index(month) + 1:02}-{int(date):02}")
        if total := re.search(r"Php ([\d,]+\.\d\d)", text):
            say("amount", number, total[0], total[1].replace(",", ""), "PHP")
        if reference := re.search(r"No\. (\S+)", text):
            say("reference", number, reference[1])
        if tin := re.search(r"TIN ([\d-]{11,})", text):
            say("tin", number, tin[1])
        if supplier := re.search(r"^.+(?:Inc|Corp)\.$", text, re.MULTILINE):
            say("supplier", number, supplier[0])
    return {"found": list(found.values())}


def facts(pages, names):
    """Of these names, what stands behind it on a page: `Monthly rent: Php
    50,000.00 from June 1, 2024`, an amount or words, and from when."""
    found = []
    nowhere = {"day": "", "page": 0, "words": ""}
    for page in pages:
        number, text = page["page"], page["text"]
        for name in names:
            for said in re.finditer(rf"^{re.escape(name)}: (.+?)(?: from (.+?))?$", text, re.MULTILINE):
                words, value, currency, first = said[1], "", "", nowhere
                if amount := re.fullmatch(r"Php ([\d,]+\.\d\d)", words):
                    value, currency = amount[1].replace(",", ""), "PHP"
                if day := DAY.fullmatch(said[2] or ""):
                    month, date, year = day.groups()
                    first = {"day": f"{year}-{MONTHS.index(month) + 1:02}-{int(date):02}", "page": number, "words": day[0]}
                found.append({"what": name, "page": number, "words": words, "value": value, "currency": currency,
                              "from": first, "until": nowhere})
    return {"found": found}


class Answers(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        asked = json.loads(self.rfile.read(int(self.headers["content-length"])))
        pages = json.loads(asked["messages"][0]["content"])["pages"]
        names = asked["output_config"]["format"]["schema"]["properties"]["found"]["items"]["properties"]["what"]["enum"]
        said = details(pages) if "document_date" in names else facts(pages, names)
        body = json.dumps({
            "id": "msg_stand_in", "type": "message", "role": "assistant", "stop_reason": "end_turn",
            "content": [{"type": "text", "text": json.dumps(said)}],
            "usage": {"input_tokens": 1500, "output_tokens": 200},
        }).encode()
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        """What was asked is in no log."""


if __name__ == "__main__":
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Answers)
    print(f"http://127.0.0.1:{server.server_port}", flush=True)
    server.serve_forever()
