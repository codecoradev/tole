#!/usr/bin/env bash
# Architecture guardrails of the CodeCora modular + thin-UI standard (#1249).
#
# Usage: scripts/arch-check.sh [kinds|size|unsafe|cora|desktop|all] [workspace-root] [--init]
#   workspace-root defaults to the repository root (the desktop mode: its
#   `desktop/` directory; the self-test points it at fixture workspaces). Needs bash, cargo and Python 3.8+. Nothing is
#   downloaded: kinds, size and unsafe use `cargo metadata --no-deps --offline`.
#   The cora mode also needs PyYAML (apt: python3-yaml), the workspace's
#   dependencies already fetched, and it COMPILES the workspace (`cargo check
#   --workspace --lib --bins --offline`, a no-op after a build of the same
#   profile).
#
# ENFORCED (a violation makes this script exit 1; CI runs it in the `Check`
# job, so no new required check name exists):
#
# kinds     (#1250, standard rules L1 to L3)
#             - every workspace crate declares `[package.metadata.tole] kind`,
#               one of core, engine, integration, os, feature, app, ffi, ui,
#               feature-ui, bin, tool;
#             - a normal dependency between workspace crates follows the
#               matrix: core on core; engine and integration on core and
#               engine; os on core; feature and app on core, engine,
#               integration, os and feature; ffi on core and app; ui and
#               feature-ui on core, app and ui; bin and tool on everything;
#             - a UI toolkit package (crossterm, ratatui, gpui*, zed*) is a
#               normal dependency of ui, feature-ui and bin crates only.
#             Build and dev dependencies are not checked (test and build
#             wiring). The module layering inside tole-core and tole-cli is a
#             test (#752, `cargo test -p tole-core --test layering`); this
#             check is the crate level above it. The desktop crates keep their
#             own stricter script, scripts/desktop-check.sh.
#
# size      (#1251, standard rule D1)
#             - every .rs file of a crate's src/, tests/, examples/ and benches/
#               and its build.rs has at most 500 lines, and the src/ of a crate
#               at most 50,000 lines (60,000 for tole-desktop and tole-desktop-model,
#               owner decision 2026-12-07);
#             - today's violations are in scripts/arch-size-allow.txt and that
#               list can only go down: a file or crate over its cap and not
#               listed fails; an entry that is smaller or larger than the
#               measured size fails (stale, or grown past its entry); an entry
#               within its cap fails (remove it);
#             - `--init` writes the first list and refuses to run when it
#               exists. No mode adds an entry: split the file instead.
#             The desktop crates keep their own check, which this one does not
#             weaken.
#
# unsafe    (#1252, standard rule D4)
#             - the root Cargo.toml sets `[workspace.lints.rust] unsafe_code =
#               "deny"` and every workspace crate has `[lints] workspace = true`,
#               so the compiler rejects an `unsafe` block, fn, impl or
#               attribute that is not in an opt-in;
#             - an opt-in is `#[allow(unsafe_code)]` (or `#![allow(...)]`, also
#               `expect` and `cfg_attr`) on a named module or function, with a
#               `SAFETY:` comment on it or within 3 lines of it;
#             - the files that hold an opt-in are exactly the files listed in
#               AGENTS.md between the `unsafe-opt-ins:start` and
#               `unsafe-opt-ins:end` marker comments: a file with an opt-in that
#               is not listed fails, and so does a listed file without one.
#             To add an opt-in: put the allow and its SAFETY comment on the
#             module or function that wraps the FFI, and add the file to the
#             AGENTS.md list in the same change.
#
# cora      (#1249)
#             - the parsed .cora.yaml (PyYAML) is held to whitelists: only
#               the known top-level keys; `ignore.files` and `review.exclude` hold only lock-file, target,
#               docs and crates/*/tests globs; `ignore` and `review` only known
#               keys; a plain `ignore.rules` string is no glob or regex and no
#               part of the rule id or the finding text;
#             - `index-breaking-change` is silenced only by a scoped
#               `ignore.rules` entry listing exact crates/<name>/src/**/*.rs
#               files, and the parsed document names it nowhere else;
#             - after `cargo check --workspace --lib --bins --offline`, rustc's
#               own dep-info (real paths) lists each file for a bin target and
#               for no lib target of any workspace crate (mod, #[path],
#               include!, macros); build scripts are skipped.
#             A tripwire against the known ways to silence the rule, not a
#             proof against every config semantic of cora (never run here).
#             Residuals: default features and the host platform only (a
#             `#[cfg(feature)]` or `#[cfg(windows)]` module in a lib is not
#             seen), and code a build.rs or proc macro generates from a scoped
#             file. Anything unprovable (no PyYAML, cargo or dep-info failing,
#             a file over 1 MiB) is exit 2.
#
# desktop   (F1.3 condition 6; NOT part of `all`: `desktop/` is a second Cargo
#           workspace, so the modes above never read it)
#             scripts/arch-desktop.py runs the kind rules (every crate declares
#             a kind, the matrix, a toolkit below a ui, feature-ui or bin crate
#             is refused: crossterm, ratatui, gpui*, zed* and the Rune crates),
#             the file and crate size caps (500 and 60,000 lines) with NO
#             allow-list, and a few desktop rules (tole-rune-ui is kind ui and
#             depends only on tole-desktop-model and the toolkit; no crate lists
#             the session host; every cargo target is under a measured directory;
#             no Cargo.toml outside `members`). `cargo metadata --no-deps
#             --offline` only: no lockfile resolution, no network. Run it from
#             the Rune workflow, which has `desktop/` and cargo.
#
# FAIL CLOSED: anything that stops a check from finishing (python3 or cargo
# missing, cargo failing, bad metadata, an exception in the helper) makes this
# script exit 2 with a message. It never prints `ok` for a check that did not
# run to the end.
#
# Exit: 0 no enforced violation, 1 an enforced rule is broken (each is printed
# as `error: path:line: message`), 2 the check could not run or usage error.
set -uo pipefail

mode="${1:-all}"
here="$(cd "$(dirname "$0")" && pwd)"
usage="usage: $0 [kinds|size|unsafe|cora|desktop|all] [workspace-root] [--init]"
if [ "$mode" = desktop ]; then root="${2:-$(cd "$here/.." && pwd)/desktop}"; else root="${2:-$(cd "$here/.." && pwd)}"; fi
init=""
if [ "${3:-}" = "--init" ]; then init="--init"; elif [ -n "${3:-}" ]; then echo "$usage" >&2; exit 2; fi
fails=0

fail() { echo "error: $*"; fails=$((fails + 1)); }

# lint <kinds|size|unsafe|cora|desktop> [--init]: run the Python rules; exit 2 unless they finished.
lint() {
  local out rc=0 err line script=arch-lint.py
  [ "$1" = desktop ] && script=arch-desktop.py
  command -v python3 > /dev/null 2>&1 || { echo "error: python3 is needed by the architecture guardrails and was not found"; exit 2; }
  err=$(mktemp)
  out=$(python3 -I "$here/$script" "$1" "$root" ${2:+"$2"} 2> "$err") || rc=$?
  if [ "$rc" -gt 1 ] || { [ "$rc" = 1 ] && ! grep -q '^error: ' <<< "$out"; }; then
    echo "error: the architecture $1 check could not finish (exit $rc); the gate is NOT passed:"
    sed 's/^/  /' "$err"
    rm -f "$err"
    exit 2
  fi
  rm -f "$err"
  while IFS= read -r line; do
    case "$line" in
      "error: "*) fail "${line#error: }" ;;
      "warning: "*|"info: "*) echo "${line#info: }" ;;
    esac
  done <<< "$out"
}

if [ -n "$init" ] && [ "$mode" != "size" ]; then echo "usage: --init is for the size mode only" >&2; exit 2; fi
case "$mode" in
  kinds) lint kinds ;;
  size) lint size "$init" ;;
  unsafe) lint unsafe ;;
  cora) lint cora ;;
  desktop) lint desktop ;;
  all) lint kinds; lint size; lint unsafe; lint cora ;;
  *) echo "$usage" >&2; exit 2 ;;
esac

if [ "$fails" -gt 0 ]; then
  echo "arch-check ($mode): $fails violation(s)"
  exit 1
fi
echo "arch-check ($mode): ok (enforced rules)"
