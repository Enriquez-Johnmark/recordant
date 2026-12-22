#!/usr/bin/env python3
"""Every ticked acceptance box of a work item in the ROADMAP names what proves
it, and what it names is there (Q2, D-175). A renamed or deleted test fails
this until the box says what proves it now. A box that no test can prove says
"no test:" and why. Every test the threat model names is there too (Q6,
D-177)."""

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ROADMAP = ROOT / "docs/planning/ROADMAP.md"
THREATS = ROOT / "docs/planning/THREAT-MODEL.md"
PATH = re.compile(r"^(?:tests|scripts|src|\.github)/[\w./-]+$")
# A test's name as we write them: words, joined.
NAME = re.compile(r"^[a-z][a-z0-9]*(?:_[a-z0-9]+){2,}$")
PROOF = re.compile(r"^(?:tests/|scripts/|\.github/)|\.test\.ts$")


def tracked() -> list[str]:
    out = subprocess.run(["git", "ls-files", "-co", "--exclude-standard"], cwd=ROOT, check=True, capture_output=True, text=True)
    return [line for line in out.stdout.splitlines() if (ROOT / line).is_file()]


def missing(quoted: list[str], words: set[str]) -> list[str]:
    """What is named but not there."""
    return [q for q in quoted if (PATH.match(q) and not (ROOT / q).exists()) or (NAME.match(q) and q not in words)]


def main() -> int:
    files = tracked()
    tests, words = set(), set()
    for name in files:
        # It names tests that are not there, to see this check fail.
        if name == "scripts/check-the-checks.sh":
            continue
        if name.endswith((".rs", ".sql", ".cjs", ".py", ".sh", ".yml", ".ts", ".tsx")):
            text = (ROOT / name).read_text(encoding="utf-8")
            words.update(re.findall(r"\w+", text))
            if name.endswith(".rs"):
                tests.update(re.findall(r"#\[laravel::test[^\n]*\]\s*(?:#\[[^\n]*\]\s*)*(?:async )?fn (\w+)", text))

    item, wrong, checked = "", [], 0
    for number, line in enumerate(ROADMAP.read_text(encoding="utf-8").splitlines(), 1):
        if heading := re.match(r"#### (W[1-9][\d.]+)", line):
            item = heading[1]
        elif line.startswith("#"):
            item = ""
        if not (item and line.startswith("- [x]")):
            continue
        checked += 1
        quoted = re.findall(r"`([^`]+)`", line)
        gone = missing(quoted, words)
        proof = [q for q in quoted if q in tests or (PROOF.search(q) and (ROOT / q).exists())]
        if gone:
            wrong.append(f"{item} (line {number}) names what is not there: {', '.join(gone)}\n    {line[6:140]}")
        elif not proof and "no test:" not in line.lower():
            wrong.append(f"{item} (line {number}) names no test\n    {line[6:140]}")
    lost = missing(re.findall(r"`([^`]+)`", THREATS.read_text(encoding="utf-8")), words)
    if wrong:
        print("\n".join(wrong))
        print(f"{len(wrong)} of {checked} ticked acceptance boxes do not say what proves them.")
    if lost:
        print(f"The threat model names what is not there: {', '.join(lost)}")
    if wrong or lost:
        return 1
    print(f"All {checked} ticked acceptance boxes name a test that is there, and so does the threat model.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
