#!/usr/bin/env python3
# Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
# Proprietary software, not open source. See LICENSE.
"""Repository consistency check (part of scripts/check.sh and CI).

Checks, over all Markdown, source, config and script files:
  1. relative Markdown links point to existing files;
  2. repository paths written in backticks (crates/..., config/..., os/...,
     scripts/..., docs/..., ground/...) exist;
  3. "docs/NN" references name an existing numbered document;
  4. every numbered doc starts with "# NN – Title", carries the copyright
     line, and is listed in README.md and docs/README.md;
  5. every source, config and script file carries the copyright notice;
  6. every aircraft type profile in config/types/ is covered by the
     compatibility test (crates/cfb-core/tests/aircraft_types.rs) and by
     the check/simulation loop in scripts/check.sh.
Exit 1 with one line per problem.
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
SKIP = {"target", ".git"}
NOTICE = "Outthinkx by Luca De Simoni"
problems = []


def files(*globs):
    for g in globs:
        for p in sorted(ROOT.glob(g)):
            if p.is_file() and not SKIP.intersection(p.relative_to(ROOT).parts):
                yield p


def rel(p):
    return p.relative_to(ROOT).as_posix()


docs = {m.group(1): p for p in files("docs/*.md") if (m := re.match(r"(\d\d)-", p.name))}
PATH_RE = re.compile(r"`((?:crates|config|scripts|os|docs|ground|\.github)/[A-Za-z0-9_./%-]+)`")
for md in files("**/*.md"):
    text = md.read_text(encoding="utf-8")
    for m in re.finditer(r"\]\(([^)\s]+)\)", text):
        target = m.group(1).split("#")[0]
        if not target or re.match(r"[a-z]+:", target):
            continue
        if not (md.parent / target).exists():
            problems.append(f"{rel(md)}: broken link {m.group(1)}")
for p in files("**/*.md", "**/*.rs", "**/*.toml", "**/*.sh", "**/*.py", "**/*.yml", "**/*.bb", "**/*.dts", "os/**/*"):
    text = p.read_text(encoding="utf-8", errors="replace")
    for m in PATH_RE.finditer(text):
        path = m.group(1).rstrip("./")
        if re.fullmatch(r"docs/\d\d", path):
            continue  # document reference, rule 3
        if not (ROOT / path).exists():
            problems.append(f"{rel(p)}: missing path `{m.group(1)}`")
    # Short forms: `cfbd/main.rs`, `cfb-drivers/link_udp.rs`, and bare
    # `edge.rs` (must exist in some crate).
    for m in re.finditer(r"`((cfb-core|cfb-drivers|cfbd|cfb-ground|cfb-maint)/([A-Za-z0-9_/-]+\.rs))`", text):
        crate, sub = m.group(2), m.group(3)
        if not any((ROOT / "crates" / crate / d / sub).exists() for d in ("src", "src/bin", "tests", ".")):
            problems.append(f"{rel(p)}: missing source `{m.group(1)}`")
    for m in re.finditer(r"`([a-z0-9_]+\.rs)`", text):
        if not any(ROOT.glob(f"crates/*/**/{m.group(1)}")):
            problems.append(f"{rel(p)}: no source file `{m.group(1)}`")
    for m in re.finditer(r"\bdocs/(\d\d)\b", text):
        if m.group(1) not in docs:
            problems.append(f"{rel(p)}: reference to docs/{m.group(1)}, no such document")

readme = (ROOT / "README.md").read_text(encoding="utf-8")
index = (ROOT / "docs/README.md").read_text(encoding="utf-8") if (ROOT / "docs/README.md").exists() else ""
if not index:
    problems.append("docs/README.md (documentation index) missing")
for num, p in docs.items():
    lines = p.read_text(encoding="utf-8").splitlines()
    if not lines or not re.match(rf"# {num} – \S", lines[0]):
        problems.append(f"{rel(p)}: first line must be '# {num} – Title'")
    if NOTICE not in "\n".join(lines[:4]):
        problems.append(f"{rel(p)}: copyright line missing near the top")
    if f"docs/{p.name}" not in readme:
        problems.append(f"README.md: {rel(p)} not listed")
    if f"({p.name})" not in index:
        problems.append(f"docs/README.md: {p.name} not listed")

for p in files("crates/**/*.rs", "config/**/*.toml", "scripts/*", "os/**/*", "ground/*", ".github/**/*.yml", "*.toml"):
    if p.suffix in {".md", ".json", ".lock"} or p.name in {"discretes.default"}:
        continue
    if NOTICE not in p.read_text(encoding="utf-8", errors="replace")[:600]:
        problems.append(f"{rel(p)}: copyright notice missing")

types_test = (ROOT / "crates/cfb-core/tests/aircraft_types.rs").read_text(encoding="utf-8")
check_sh = (ROOT / "scripts/check.sh").read_text(encoding="utf-8")
for p in files("config/types/*.toml"):
    if f"config/types/{p.name}" not in types_test:
        problems.append(f"{rel(p)}: not in crates/cfb-core/tests/aircraft_types.rs")
    if f" {p.stem}:" not in check_sh:
        problems.append(f"{rel(p)}: not in the profile loop of scripts/check.sh")

for line in problems:
    print(line)
print(f"doccheck: {len(problems)} problem(s)")
sys.exit(1 if problems else 0)
