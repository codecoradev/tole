#!/usr/bin/env bash
# Self-test of scripts/ci/pr-size.sh (the PR Size Standard v1.2 measure):
# builds a throwaway worktree with fixture commits and checks the counted
# files, lines and the exclusion of the Cora ignore list. Exits 0 on pass.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
work="$(mktemp -d)"
cleanup() { git worktree remove --force "$work" >/dev/null 2>&1 || true; rm -rf "$work"; }
trap cleanup EXIT

if ! git -C "$root" worktree add "$work" origin/develop >/dev/null 2>&1; then
    echo "test-pr-size: could not add a worktree at $work (is origin/develop fetched?)" >&2
    exit 2
fi
cd "$work"
base="origin/develop"
run() { sh "$here/pr-size.sh" "$base" 2>&1; }

# fixture 1: one code file, one docs file (docs/** is Cora-ignored: it must not count)
git -c user.name=tester -c user.email=test@example.com \
    -c commit.gpgsign=false commit --allow-empty -qm "fixture base" 2>/dev/null || true
echo "// t" >> crates/tole-core/src/lib.rs
mkdir -p docs && echo "# n" >> docs/size-note.md
git -c user.name=tester -c user.email=test@example.com -c commit.gpgsign=false add -A && git -c user.name=tester -c user.email=test@example.com -c commit.gpgsign=false commit -qm "fixture: one code, one docs"
out="$(run)"
echo "$out" | grep -q "1 files, 1 changed lines" || { echo "FAIL: docs/** must not count: $out"; exit 1; }
echo "$out" | grep -q "1 excluded" || { echo "FAIL: the ignored count is wrong: $out"; exit 1; }

# fixture 2: a lockfile change must not count either (the file count stays 1
# and only the first fixture's line is there; the lock's line is excluded)
echo "{}" > Cargo.lock
echo "// t2" >> crates/tole-core/src/lib.rs
git -c user.name=tester -c user.email=test@example.com -c commit.gpgsign=false add -A && git -c user.name=tester -c user.email=test@example.com -c commit.gpgsign=false commit -qm "fixture: lockfile does not count"
out="$(run)"
echo "$out" | grep -q "1 files, 2 changed lines" || { echo "FAIL: the lockfile must not count: $out"; exit 1; }
echo "$out" | grep -q "2 excluded" || { echo "FAIL: the ignored count did not grow: $out"; exit 1; }

# fixture 3: the target warning above 15 files
for i in $(seq 1 18); do echo "// x$i" > "crates/tole-core/src/f$i.rs"; done
git -c user.name=tester -c user.email=test@example.com -c commit.gpgsign=false add -A && git -c user.name=tester -c user.email=test@example.com -c commit.gpgsign=false commit -qm "fixture: 18 files"
out="$(run)"
echo "$out" | grep -q "WARNING: above the target of 15 files" || { echo "FAIL: the file target warning is missing: $out"; exit 1; }

# fixture 4: the ceiling line above 1,500 lines
python3 - <<'PY'
with open("crates/tole-core/src/lib.rs", "a") as f:
    for i in range(1600):
        f.write("line\n")
PY
git -c user.name=tester -c user.email=test@example.com -c commit.gpgsign=false add -A && git -c user.name=tester -c user.email=test@example.com -c commit.gpgsign=false commit -qm "fixture: over the line ceiling"
out="$(sh "$here/pr-size.sh" "$base" 2>&1)"
echo "$out" | grep -q "ABOVE THE CEILING" || { echo "FAIL: the ceiling line is missing: $out"; exit 1; }

echo "test-pr-size: ok"
