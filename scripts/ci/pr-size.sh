#!/usr/bin/env bash
# The PR size measure of the CodeCora PR Size Standard v1.2 (uteke doc
# codecora-pr-size-standard, topic 14 of codecora-standards-index): count the
# files and the changed lines a reviewer must read, EXCLUDING the Cora review
# ignore list (.cora.yaml ignore.files) and lockfiles — what the review does
# not read does not count for the size either, so the Cora ignore and the
# size rule cannot drift apart (the standard says exactly this list).
#
# It WARNS, it does not fail (the standard v1.2: "measure first as a warning"
# for repos without a month of numbers; tole is one of them). Above the
# ceilings it asks for a written reason under ## Why in the PR body.
#
# Usage (local or CI, from the repository root):
#   sh scripts/ci/pr-size.sh [BASE_REF]
# BASE_REF defaults to origin/develop.
#
# Targets: <= 15 files, < 1,000 lines. Ceilings: 20 files, 1,500 lines.
set -euo pipefail

base="${1:-origin/develop}"
target_files=15
ceiling_files=20
target_lines=1000
ceiling_lines=1500

command -v python3 >/dev/null || { echo "pr-size: python3 is required" >&2; exit 2; }
git rev-parse --verify "$base" >/dev/null 2>&1 || { echo "pr-size: base ref '$base' not found" >&2; exit 2; }

# The Cora ignore globs, read from .cora.yaml as it is on the base branch
# (a PR cannot loosen the patterns it is measured by).
python3 - "$base" "$target_files" "$ceiling_files" "$target_lines" "$ceiling_lines" <<'PY'
import os, subprocess, sys

base = sys.argv[1]
target_files, ceiling_files, target_lines, ceiling_lines = (int(v) for v in sys.argv[2:6])
try:
    import yaml
except ImportError:
    print("pr-size: PyYAML is required to read .cora.yaml", file=sys.stderr)
    sys.exit(2)

cora = subprocess.run(["git", "show", f"{base}:.cora.yaml"], capture_output=True, text=True, check=True).stdout
cfg = yaml.safe_load(cora)
globs = (cfg.get("review") or {}).get("exclude") or []

def matches(path: str) -> bool:
    for g in globs:
        g = g.rstrip("/")
        if path == g:
            return True
        # a directory glob ("docs/**", "evals/data/") covers everything under it
        if path.startswith(g if g.endswith("/") else g + "/") or (g.endswith("/**") and path.startswith(g[:-2])):
            return True
        if "*" in g or "?" in g or "[" in g:
            import fnmatch
            if fnmatch.fnmatch(path, g):
                return True
    return False

diff = subprocess.run(
    ["git", "diff", "--numstat", f"{base}...HEAD"],
    capture_output=True, text=True, check=True,
).stdout

files, added, deleted, ignored = 0, 0, 0, 0
for line in diff.splitlines():
    if not line.strip():
        continue
    a, d, path = line.split("\t", 2)
    if matches(path) or path.endswith(".lock") or path == "package-lock.json":
        ignored += 1
        continue
    files += 1
    if a != "-":
        added += int(a)
    if d != "-":
        deleted += int(d)

print(f"pr-size: {files} files, {added + deleted} changed lines (+{added} -{deleted}); {ignored} excluded by the Cora ignore list")
msg = []
if files > target_files:
    msg.append(f"above the target of {target_files} files")
if added + deleted > target_lines:
    msg.append(f"above the target of {target_lines} changed lines")
if msg:
    print(f"pr-size: WARNING: {', and '.join(msg)} — consider a split")
if files > ceiling_files or added + deleted > ceiling_lines:
    print(
        f"pr-size: ABOVE THE CEILING ({ceiling_files} files, {ceiling_lines} lines): the PR body"
        " needs a written reason under ## Why (or a split; a pure move and a dependency"
        " upgrade are the usual reasons)"
    )
PY
