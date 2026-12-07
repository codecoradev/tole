#!/usr/bin/env python3
"""Size and crate-kind guard of the second workspace, `desktop/` (F1.3 condition 6).

Called by scripts/arch-check.sh (`arch-check.sh desktop [desktop-root]`), which
documents the rules; run it through that script.

    arch-desktop.py desktop <desktop-workspace-root>

`desktop/` is its own Cargo workspace (the Rune crates; AGENTS.md section 1), so
`arch-check.sh all` never reads it. This script runs the same rules of
scripts/arch-lint.py on it (it imports them, so the two cannot drift), with the
differences below. Output, exit codes and the fail-closed rule are the same:
`error: path:line: message` per finding, exit 0 none, 1 an error, 2 the check
could not run (cargo failed, bad metadata, an unreadable file, a crate without
source, an exception), and the caller must treat exit 2 as a failed gate.

Rules:
- every crate of the workspace declares `[package.metadata.tole] kind`, a normal
  dependency between workspace crates follows the matrix (arch-lint.py), and a
  toolkit package is a normal dependency of ui, feature-ui and bin crates only.
  The toolkit is crossterm, ratatui, gpui*, zed* and, here, the Rune crates (a
  package named `rune` or `rune-*`, or one whose source is the Rune git URL, as
  `procwatch` is);
- `tole-rune-ui` exists, is kind `ui`, and depends (normal dependencies) only on
  `tole-desktop-model` and the toolkit;
- no crate lists the session host (tole-cli, tole-core, tole-tui) in any kind
  of dependency (AGENTS.md section 1: the desktop is a thin client);
- at most 500 lines per .rs file (src/, tests/, examples/, benches/, build.rs)
  and 50,000 per crate src/. There is NO allow-list for `desktop/`: a violation
  is an error to fix by splitting, never an entry to add;
- every cargo target of a crate is a file under one of those directories (a
  target elsewhere would not be measured), and every Cargo.toml under the root
  (not under a top-level `target/`) belongs to a workspace member (a crate that
  is not in `members` would not be read at all).

`cargo metadata --no-deps --offline` only: no lockfile resolution, no network.
Python 3.8+, standard library only.
"""
import importlib.util
import os
import sys
import traceback

HERE = os.path.dirname(os.path.abspath(__file__))
_spec = importlib.util.spec_from_file_location("arch_lint", os.path.join(HERE, "arch-lint.py"))
arch = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(arch)

RUNE_URL = "github.com/anomalyco/rune"
# Crates that must exist and the kind each must declare.
REQUIRED_KINDS = {"tole-rune-ui": "ui"}
# Workspace-external crates a crate may depend on besides the toolkit (normal dependencies).
ONLY_DEPS = {"tole-rune-ui": {"tole-desktop-model"}}
SESSION_HOST = {"tole-cli", "tole-core", "tole-tui"}  # normalised names (arch.norm)


def is_desktop_toolkit(dep):
    """The toolkit of the desktop workspace: the main list plus the Rune crates."""
    name = arch.norm(dep["name"])
    return (arch.is_toolkit(name) or name == "rune" or name.startswith("rune-")
            or RUNE_URL in (dep.get("source") or ""))


def check_desktop(packages, report):
    """The kind rules and the dependency rules of this module over the loaded packages.
    Returns the declared kinds. `report(path, line, message)` takes manifest paths."""
    kinds = arch.check_kinds(packages, report, toolkit=is_desktop_toolkit)
    by_name = {p["name"]: p for p in packages}
    for name, want in sorted(REQUIRED_KINDS.items()):
        pkg = by_name.get(name)
        if pkg is None:
            report("Cargo.toml", 1, f"{name}: the crate is not a member of the workspace (the guard expects it as kind {want}; "
                                    f"if it was renamed or moved, change REQUIRED_KINDS in scripts/arch-desktop.py)")
        elif name in kinds and kinds[name] != want:
            report(pkg["manifest"], 1, f"{name} is kind {kinds[name]}: it must be {want}")
    for pkg in packages:
        allowed = ONLY_DEPS.get(pkg["name"])
        for dep in pkg.get("deps", []):
            if arch.norm(dep["name"]) in SESSION_HOST:
                report(pkg["manifest"], 1, f"{pkg['name']} depends on {dep['name']} ({dep.get('kind')}): the desktop is a thin client "
                                           f"and lists none of {', '.join(sorted(SESSION_HOST))}")
            if (allowed is not None and dep.get("kind") == "normal" and dep["name"] not in allowed
                    and not is_desktop_toolkit(dep)):
                report(pkg["manifest"], 1, f"{pkg['name']} depends on {dep['name']}: it may depend only on "
                                           f"{', '.join(sorted(allowed))} and the toolkit")
    return kinds


def check_sizes(files, crates, report):
    """Rule D1 with no allow-list: every file over 500 lines and every crate src/ over 60,000 (owner decision 2026-12-07) is an error."""
    for name, lines in sorted(files.items()):
        if lines > arch.MAX_FILE_LINES:
            report(name, 1, f"{lines} lines, over the {arch.MAX_FILE_LINES}-line cap for a file; desktop/ has no allow-list: split it")
    for name, lines in sorted(crates.items()):
        if lines > arch.MAX_DESKTOP_CRATE_LINES:
            report("Cargo.toml", 1, f"crate {name}: src/ has {lines} lines, over the {arch.MAX_DESKTOP_CRATE_LINES}-line cap; "
                                    f"desktop/ has no allow-list: split the crate")


def check_targets(packages, root, report):
    """Every cargo target is a file the size walk reads (src/, tests/, examples/, benches/ or build.rs)."""
    for pkg in packages:
        crate = os.path.normpath(pkg["dir"])
        measured = [os.path.join(crate, sub) + os.sep for sub in arch.SOURCE_DIRS]
        for path in pkg.get("targets", []):
            full = os.path.normpath(path)
            if not (full == os.path.join(crate, "build.rs") or any(full.startswith(m) for m in measured)):
                report(pkg["manifest"], 1, f"{pkg['name']}: the target {os.path.relpath(full, root)} is outside "
                                           f"{', '.join(arch.SOURCE_DIRS)} and build.rs, so its size is not measured: move it there")


def check_members(packages, root, report):
    """Every Cargo.toml under the root is the root's or a member's: a crate left out of `members` is not read."""
    known = {os.path.realpath(os.path.join(root, "Cargo.toml"))}
    known |= {os.path.realpath(os.path.join(root, p["manifest"])) for p in packages}
    for here, dirs, names in os.walk(root, followlinks=False, onerror=arch._walk_error):
        if os.path.normpath(here) == os.path.normpath(root):
            dirs[:] = [d for d in dirs if d != "target"]
        dirs.sort()
        if "Cargo.toml" in names and os.path.realpath(os.path.join(here, "Cargo.toml")) not in known:
            report(os.path.relpath(os.path.join(here, "Cargo.toml"), root).replace(os.sep, "/"), 1,
                   "a Cargo.toml that is not a member of the workspace: add it to `members` (or remove it), "
                   "or the guard does not read this crate")


def run_desktop(root):
    if not os.path.isfile(os.path.join(root, "Cargo.toml")):
        raise RuntimeError(f"{root}: no Cargo.toml, not a Cargo workspace root (the desktop guard cannot run)")
    repo = os.path.dirname(HERE)
    label = os.path.relpath(os.path.realpath(root), os.path.realpath(repo)).replace(os.sep, "/") + "/"
    if label.startswith("../") or label == "./":
        label = ""

    def report(path, line, msg):
        arch.error(label + path, line, msg)

    packages = arch.load_packages(root)
    kinds = check_desktop(packages, report)
    check_targets(packages, root, report)
    check_members(packages, root, report)
    files, crates = arch.measure(packages, root)
    check_sizes(files, crates, report)
    biggest = max(files, key=files.get) if files else "-"
    arch.info(f"desktop: {len(packages)} crates ({', '.join(f'{n} {k}' for n, k in sorted(kinds.items()))}); "
              f"{len(files)} source files measured, the largest {biggest} with {files.get(biggest, 0)} lines "
              f"(cap {arch.MAX_FILE_LINES}); crate src/ lines: {', '.join(f'{n} {v}' for n, v in sorted(crates.items()))} "
              f"(cap {arch.MAX_DESKTOP_CRATE_LINES}); no allow-list")


def main(argv):
    if len(argv) != 3 or argv[1] != "desktop":
        print(__doc__, file=sys.stderr)
        return 2
    try:
        run_desktop(argv[2])
    except Exception as exc:  # fail closed: never print "ok" for a run that did not finish
        print(f"arch-desktop: could not finish: {exc}", file=sys.stderr)
        traceback.print_exc(file=sys.stderr)
        return 2
    for severity, text in arch.findings:
        print(f"{severity}: {text}")
    return 1 if any(s == "error" for s, _ in arch.findings) else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
