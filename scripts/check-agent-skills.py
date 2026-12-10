#!/usr/bin/env python3
"""Check the agent skills and instructions (.agents/skills, AGENTS.md,
CLAUDE.md and .claude/skills) so they cannot quietly go stale.

Fails when:
- a skill's front matter is missing, misnamed or too long (Agent Skills format);
- a skill has no Claude Code link in .claude/skills, or a link dangles;
- AGENTS.md and the skills folder list different skills;
- CLAUDE.md does not import AGENTS.md;
- a Markdown link, `scripts/...` or `tests/...` file, or `npm run` script named
  in the skills or AGENTS.md does not exist;
- the docs helper cannot find the framework docs, or a framework guide named in
  a skill (`something.md`) is not among them (for example after an upgrade).

Usage: python3 scripts/check-agent-skills.py
"""

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SKILLS = ROOT / ".agents" / "skills"
CLAUDE_SKILLS = ROOT / ".claude" / "skills"
NAME = re.compile(r"^[a-z0-9]+(-[a-z0-9]+)*$")

problems: list[str] = []


def problem(message: str) -> None:
    problems.append(message)


def front_matter(path: Path) -> dict[str, str]:
    text = path.read_text(encoding="utf-8")
    if not text.startswith("---\n"):
        problem(f"{path.relative_to(ROOT)}: no front matter")
        return {}
    end = text.find("\n---\n", 4)
    if end < 0:
        problem(f"{path.relative_to(ROOT)}: front matter is not closed")
        return {}
    fields = {}
    for line in text[4:end].splitlines():
        key, sep, value = line.partition(":")
        if sep:
            fields[key.strip()] = value.strip()
    return fields


skills = sorted(p.name for p in SKILLS.iterdir() if p.is_dir())
if not skills:
    problem("no skills found in .agents/skills")

docs_text = {}
for name in skills:
    skill_file = SKILLS / name / "SKILL.md"
    if not skill_file.is_file():
        problem(f"skill {name} has no SKILL.md")
        continue
    fields = front_matter(skill_file)
    if fields.get("name") != name:
        problem(f"skill {name}: front matter name is {fields.get('name')!r}, expected {name!r}")
    if not NAME.match(name) or len(name) > 64:
        problem(f"skill {name}: name must be lower-case words joined by hyphens, at most 64 characters")
    description = fields.get("description", "")
    if not description:
        problem(f"skill {name}: no description")
    elif len(description) > 1024:
        problem(f"skill {name}: description is {len(description)} characters (at most 1024)")
    docs_text[skill_file] = skill_file.read_text(encoding="utf-8")

    link = CLAUDE_SKILLS / name
    if not link.is_symlink():
        problem(f".claude/skills/{name} is missing (Claude Code would not see the skill)")
    elif link.resolve() != (SKILLS / name).resolve():
        problem(f".claude/skills/{name} points at {link.resolve()}, not .agents/skills/{name}")

if CLAUDE_SKILLS.is_dir():
    for entry in CLAUDE_SKILLS.iterdir():
        if entry.name not in skills:
            problem(f".claude/skills/{entry.name} has no skill in .agents/skills")
        elif not entry.exists():
            problem(f".claude/skills/{entry.name} is a dangling link")

agents_md = ROOT / "AGENTS.md"
agents_text = agents_md.read_text(encoding="utf-8")
listed = set(re.findall(r"^- `([a-z0-9-]+)`:", agents_text, re.MULTILINE))
if listed != set(skills):
    problem(f"AGENTS.md lists {sorted(listed)}, the skills folder has {skills}")

claude_md = ROOT / "CLAUDE.md"
if not claude_md.is_file() or not re.search(r"^@AGENTS\.md$", claude_md.read_text(encoding="utf-8"), re.MULTILINE):
    problem("CLAUDE.md must import AGENTS.md (a line that reads @AGENTS.md)")

# Files, links and npm scripts named in the instructions must exist.
package = json.loads((ROOT / "package.json").read_text(encoding="utf-8"))
npm_scripts = set(package.get("scripts", {}))
documents = dict(docs_text)
documents[agents_md] = agents_text
documents[SKILLS / "README.md"] = (SKILLS / "README.md").read_text(encoding="utf-8")
for path, text in documents.items():
    where = path.relative_to(ROOT)
    for target in re.findall(r"\]\(([^)#\s]+)(?:#[^)]*)?\)", text):
        if re.match(r"^[a-z]+://", target):
            continue
        if not (path.parent / target).exists():
            problem(f"{where}: link to {target} does not exist")
    for script in re.findall(r"npm run (?:--silent )?([a-z:-]+)", text):
        if script not in npm_scripts:
            problem(f"{where}: `npm run {script}` is not a script in package.json")
    for file in re.findall(r"`((?:scripts|tests)/[A-Za-z0-9_./-]+\.(?:sh|py|rs|cjs))", text):
        if not (ROOT / file).exists():
            problem(f"{where}: {file} does not exist")

# The docs helper must work, and every framework guide a skill names must exist.
helper = SKILLS / "writing-laravel-rust-apps" / "scripts" / "docs-path.mjs"
try:
    # The helper reads Cargo's metadata offline, which needs every crate in
    # Cargo.lock, including other platforms' crates that a build never
    # downloads. On a fresh machine or a cold CI cache, fetch them first.
    subprocess.run(["cargo", "fetch", "--locked"], cwd=ROOT, check=True,
                   capture_output=True, text=True)
    docs = Path(subprocess.run(["node", str(helper)], cwd=ROOT, check=True,
                               capture_output=True, text=True).stdout.strip())
except subprocess.CalledProcessError as error:
    problem(f"the docs helper failed: {' '.join(error.cmd)}: {error.stderr.strip()}")
    docs = None
except FileNotFoundError as error:
    problem(f"the docs helper failed: {error}")
    docs = None
if docs is not None:
    if not (docs / "documentation.md").is_file():
        problem(f"the docs helper printed {docs}, which has no documentation.md")
    else:
        for path, text in docs_text.items():
            for guide in sorted(set(re.findall(r"`([a-z-]+\.md)`", text))):
                if guide in {"SKILL.md", "README.md", "AGENTS.md", "CLAUDE.md", "TESTING.md", "UPGRADING.md", "ROADMAP.md", "DECISION-LOG.md"}:
                    continue
                if not (docs / guide).is_file():
                    problem(f"{path.relative_to(ROOT)}: framework guide {guide} is not in the installed docs")

if problems:
    print("Agent skills check failed:")
    for message in problems:
        print(f"  - {message}")
    sys.exit(1)

print(f"Agent skills check passed: {len(skills)} skills, all linked for Claude Code and listed in AGENTS.md.")
