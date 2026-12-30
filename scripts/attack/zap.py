#!/usr/bin/env python3
"""What scripts/attack.sh asks of a running ZAP (Q6, D-178).

  zap.py wait       until it answers
  zap.py attack F   send every request recorded so far again, with attacks in
                    it, while flow F's app and database are still there
  zap.py report     what was found; fails for anything not accepted below
"""

import json
import os
import re
import sys
import time
import urllib.parse
import urllib.request
from pathlib import Path

ZAP = os.environ.get("ZAP_PROXY", "http://127.0.0.1:8090")
APP = "http://127.0.0.1:8000"
SITE = re.compile(r"^http://(?:127\.0\.0\.1|localhost):8000(?:/|$)")

# What the attacks look for: the faults an app like ours could have. The rest
# of ZAP's rules are for other databases, servers and frameworks.
ATTACKS = {
    6: "path traversal",
    7: "remote file inclusion",
    20019: "redirect to another site",
    30002: "format strings",
    40003: "header injection",
    40008: "tampered parameters",
    40012: "script, reflected",
    40014: "script, stored",
    40016: "script, stored (its start)",
    40017: "script, stored (its search)",
    40018: "SQL injection",
    40022: "SQL injection, PostgreSQL by time",
    40034: ".env files",
    90019: "server-side code",
    90020: "commands",
    90035: "server-side templates",
}

# What would end the sessions the other requests are sent with: signing out,
# and wrong passwords and codes, which lock the person out.
LEFT_OUT = [
    r".*/logout$",
    r".*/login.*",
    r".*/confirm-password$",
    r".*/account/(password|sessions|devices).*",
    r".*/companies/.*/switch.*",
    r".*/build/.*",
]

# Findings we accept: the name, where (the address, a space, the parameter,
# on the next line what ZAP says of it, then what it sent, and last what kind of
# answer that had) and why.
ACCEPTED: list[tuple[str, str, str]] = [
    ("CSP: style-src unsafe-inline", r"", "the notification library adds inline styles; scripts stay ours alone (D-170)"),
    ("Cookie No HttpOnly Flag", r" XSRF-TOKEN$", "our own scripts read this one; the session's cookie is HttpOnly (tests/headers.rs)"),
    (
        "Cross Site Scripting Weakness (Persistent in JSON Response)",
        r"",
        "what was typed comes back as typed, in JSON; the page writes it as text",
    ),
    # The same, among the names of earlier attacks: the next one then seems to
    # stand in a script of theirs. In a page it is still a finding.
    (
        "Cross Site Scripting (Persistent)",
        r"^answered with application/json",
        "no browser runs JSON (nosniff), and in the page itself nothing typed ends a script (tests/headers.rs)",
    ),
    # It saves a form twice and compares the answers, which differ here after
    # every save. SQL in an answer, by an error or by time, is still a finding.
    (
        "SQL Injection",
        r"^The page results were successfully manipulated using the boolean conditions",
        "a guess from two answers that differ anyway; no SQL is built at run time (Semgrep: no-sql-built-at-runtime)",
    ),
    # The other guess of the same rule: "2/2" is answered as "2" was, since the
    # scan was split by then and every answer is that it is not in the Inbox.
    (
        "SQL Injection",
        r"/inbox/[0-9A-Z]{26}/split parts\[\d+\]\nThe original page results were successfully replicated using the expression",
        "pages are read as numbers before any query, and 2/2 is none (tests/splitting.rs: what_is_not_split_is_refused_with_the_reason)",
    ),
    # And "80/2" as "40" was: neither is more than the page shows anyway, for a
    # Document with few entries in its log.
    (
        "SQL Injection",
        r"/documents/[0-9A-Z]{26}\?\S* entries\nThe original page results were successfully replicated using the expression",
        "read as a whole number before any query, and 80/2 is none (tests/document_page.rs)",
    ),
    # And "101000/2" as "50500" was, for a Fact that an attack before it had
    # corrected: another took its place, so whatever is sent to it is a 404.
    (
        "SQL Injection",
        r"(?s)/documents/[0-9A-Z]{26}/facts/[0-9A-Z]{26} \w+\nThe original page results were successfully replicated using the expression.*\nanswered 404 ",
        "a Fact that is no more, whatever is sent (tests/facts.rs: one_is_ended_corrected_and_taken_back)",
    ),
    # Twelve digits in a row that could be a card's number, in the signature of
    # an address to upload to. Anywhere else in an answer it is a finding.
    (
        "PII Disclosure",
        r"^found nowhere but in the signature of an address of the storage$",
        "64 random hexadecimal digits, which now and then have such a number among them",
    ),
    # It sends the last word of the address and finds that the answer is no
    # error. Any other path it tries there is still a finding.
    (
        "Path Traversal",
        r"/(contacts|projects)/[0-9A-Z]{26}/files (request|document_type|folder|link_type)\n\nfiles$",
        "read as an id, and as none when it is not one; never a path, and stored files have names we make up (D-188)",
    ),
]


def accepted(alert: dict) -> bool:
    """Whether what was found is explained above; what was sent and answered is
    there only once it was asked for."""
    message = alert.get("message", {})
    header = message.get("responseHeader", "")
    status = re.match(r"HTTP/\S+ (\d{3})", header)
    kind = re.search(r"(?im)^content-type: *(\S+?);?\s", header)
    seen = [
        f"{alert['url']} {alert['param']}",
        alert["other"],
        alert["attack"],
        f"answered with {kind[1] if kind else 'nothing kept'}",
        f"answered {status[1] if status else 'nothing kept'} ",
    ]
    evidence, body = alert.get("evidence", ""), message.get("responseBody", "")
    if evidence and evidence in body and evidence not in re.sub(r"X-Amz-Signature=[0-9a-f]{64}\b", "", body):
        seen.append("found nowhere but in the signature of an address of the storage")
    return any(alert["name"] == name and re.search(where, "\n".join(seen), re.M) for name, where, _ in ACCEPTED)


def ask(path: str, **given: str | int) -> dict:
    url = f"{ZAP}/JSON/{path}/?{urllib.parse.urlencode(given)}"
    # Straight to it, whatever proxy the machine has.
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    with opener.open(url, timeout=60) as answer:
        return json.load(answer)


def wait() -> int:
    for _ in range(120):
        try:
            print(f"ZAP {ask('core/view/version')['version']}")
            break
        except OSError:
            time.sleep(1)
    else:
        print("ZAP did not start")
        return 1
    # Chosen from what is seen, never followed: ZAP's own spider is not used,
    # and `attack` names our app alone.
    ask("ascan/action/setOptionThreadPerHost", Integer=6)
    ask("ascan/action/disableAllScanners")
    ask("ascan/action/enableScanners", ids=",".join(map(str, ATTACKS)))
    for left_out in LEFT_OUT:
        ask("ascan/action/excludeFromScan", regex=left_out)
    # The browser sends a file straight to the storage, whose answers are not
    # ours to judge. ZAP writes the whole file into each finding about it, which
    # is more than it can hand over.
    ask("core/action/excludeFromProxy", regex=r"^http://127\.0\.0\.1:9000/.*")
    return 0


def read() -> None:
    """Until every recorded answer has been read for faults."""
    while int(ask("pscan/view/recordsToScan")["recordsToScan"]) > 0:
        time.sleep(1)


def alerts() -> list[dict]:
    """All that was found so far, a thousand at a time: ZAP writes an answer
    in memory as one text, and has none left for ten thousand of them. It counts
    from 1."""
    all_of_them: list[dict] = []
    while part := ask("alert/view/alerts", start=len(all_of_them) + 1, count=1000)["alerts"]:
        all_of_them += part
    return all_of_them


def found_file() -> Path:
    return Path(os.environ["FLOWS_DIR"], "found.jsonl")


def each_once(found: list[dict]) -> list[dict]:
    """What there is to look at, once each: tens of thousands of attacks on one
    form find the same thing as often, and all of it would not fit in memory
    beside ZAP when the report is made."""
    different: dict[tuple, dict] = {}
    for a in found:
        if a["risk"] != "Informational" and SITE.match(a["url"]):
            different.setdefault((a["pluginId"], a["risk"], a["name"], a["method"], a["url"], a["param"], a["attack"]), a)
    return list(different.values())


def attack(flow: str) -> int:
    """Send each of `flow`'s requests again. Fails when the app had an error
    of its own, in the flow or under attack."""
    read()
    sites = [site for site in ask("core/view/sites")["sites"] if SITE.match(site)]
    signed_out = asked = 0
    for site in sites:
        scan = ask("ascan/action/scan", url=site, recurse="true")["scan"]
        while int(ask("ascan/view/status", scanId=scan)["status"]) < 100:
            time.sleep(2)
        sent = ask("ascan/view/messagesIds", scanId=scan)["messagesIds"]
        for one in sent[:: max(1, len(sent) // 100)]:
            answer = ask("core/view/message", id=one)["message"]["responseHeader"]
            asked += 1
            signed_out += bool(re.search(r"(?im)^location: \S*/login$", answer))
    log = Path(os.environ["FLOWS_DIR"], f"{flow}-web.log").read_text(encoding="utf-8", errors="replace")
    answers = re.findall(r"^(?:GET|POST|PUT|PATCH|DELETE) +(\d{3}) +(\S+)", log, re.M)
    errors = sorted({path for status, path in answers if status.startswith("5")})
    print(f"{flow}: {len(answers)} answers, {len(errors)} addresses answered with an error of the app's own")
    for path in errors[:20]:
        print(f"    {path}")
    # The next flow has a database of its own, where these requests mean
    # nothing. Forgetting them forgets what the attacks found, so that is
    # written down first, and then forgotten too, for ZAP keeps it in memory.
    read()
    with found_file().open("a", encoding="utf-8") as kept:
        for alert in each_once(alerts()):
            # With what was sent and answered, to see whether it is true.
            if not accepted(alert):
                alert["message"] = ask("core/view/message", id=alert["messageId"])["message"]
            kept.write(json.dumps(alert) + "\n")
    ask("alert/action/deleteAllAlerts")
    for site in sites:
        ask("core/action/deleteSiteNode", url=site)
    ask("ascan/action/removeAllScans")
    # Attacks on the sign-in page alone would find nothing and prove nothing.
    if signed_out * 2 > asked:
        print(f"    {signed_out} of {asked} attacks looked at were sent to sign in: they reached no page")
        return 1
    return int(bool(errors))


def report() -> int:
    read()
    all_of_them = alerts()
    if found_file().exists():
        all_of_them += [json.loads(line) for line in found_file().read_text(encoding="utf-8").splitlines()]
    found: dict[tuple[int, str, str], list[dict]] = {}
    # Many are found again in every flow.
    for alert in each_once(all_of_them):
        key = (int(alert["pluginId"]), alert["risk"], alert["name"])
        found.setdefault(key, []).append(alert)
    wrong = 0
    for (rule, risk, name), same in sorted(found.items()):
        left = [alert for alert in same if not accepted(alert)]
        print(f"{'accepted' if not left else risk}: {name} (rule {rule}), {len(same)} times")
        for alert in left[:5]:
            print(f"    {alert['method']} {alert['url']} {alert['param']!r} {alert['attack'][:80]!r} {alert['evidence'][:80]!r}")
        wrong += bool(left)
    pages = int(ask("core/view/numberOfMessages")["numberOfMessages"])
    print(f"{pages} requests seen, {wrong} kinds of finding to look at")
    if pages < 100:
        print("Too few: the flows did not go through ZAP")
        return 1
    return int(wrong > 0)


if __name__ == "__main__":
    sys.exit({"wait": wait, "attack": attack, "report": report}[sys.argv[1]](*sys.argv[2:]))
