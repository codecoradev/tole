# The Rune desktop workspace (`desktop/`), F2 of the Rune track (epic #1378;
# the owner decision of 2026-12-03, docs/desktop-design.md section 0.3: the
# Rune crates live in a second, separate workspace, so this one's
# `cargo test --workspace` never builds the Rune stack).

# The F1.2 gate harness of #1380: a minimal Rune app that draws the tole
# shell, a 2,000-row streaming transcript and a composer from
# `tole-desktop-model` fixtures (no serve), with the gate scripts and the
# headless mode.
#
# Run it:
#   cd desktop
#   cargo run -p tole-rune-harness                     # the transcript scene
#   cargo run -p tole-rune-harness -- --scene shell    # the shell scene
#   cargo run -p tole-rune-harness -- --scene hostile  # the hostile corpus (R6)
#   cargo run -p tole-rune-harness -- --snap out.png --tree out.json   # headless
#
# Two headless runs with the same arguments are byte-identical (the app has
# no clock and no network). The accessibility tree (`--tree`) names the rail,
# the sidebar groups, the transcript and the composer — the R5 evidence — and
# a debug build carries Rune's full headless CLI (`--snap`, `--tree`,
# `--script`, `--list-scenes`).
#
# The Rune revision is pinned in `Cargo.toml` (twelve lines, the eight
# patches included), `harness/src/pin.rs` and `deny.toml`; the pin test
# (`cargo test -p tole-rune-harness`) fails when they disagree. A bump is its
# own pull request and re-runs R1.
#
# Licence and source policy: `deny.toml` here (run `cargo deny check licenses
# bans sources` from this directory). The main workspace's `deny.toml` keeps
# `unknown-git = "deny"` and its shorter allow list — the main workspace
# never sees the Rune graph.
