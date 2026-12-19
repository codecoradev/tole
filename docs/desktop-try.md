# Trying the Rune desktop (macOS)

> **Status (2026-12-11): deferred.** The current focus is the delegation-agent
> faces (CLI, TUI, ACP, serve, mission); the desktop track resumes from
> #1028-#1044. This page describes the build as it was last tried.

How to run the native Rune desktop window (`tole-desktop-rune`) from a CI build,
without a Rust toolchain. The window is a client of a local `tole serve`; it
starts that serve itself. What the window does and does not do yet is in
[desktop/README.md](../desktop/README.md), "Running on a live serve".

Status of this page: the build workflow was linted and its cargo commands were
checked on Linux, but nothing here has been run on a Mac or in a window by the
author (no display, no Mac). Where a step is an expectation and not something
that was seen, it says so. If a step does not behave as written, that is a
finding: see "Reporting problems".

## 1. Get the build

The workflow is `.github/workflows/rune-desktop-build.yml` ("Rune Desktop
Build"). It builds in release mode, on a GitHub runner:

- `tole-desktop-rune` from the `desktop/` workspace
  (`cargo build --locked --release -p tole-rune-app`), and
- `tole` from the root workspace (`cargo build --locked --release -p tole-cli`).

Both are needed: the window starts the `tole` it finds next to itself, else in
an absolute directory of `PATH`, so the build ships the two side by side.

Targets are macOS Apple Silicon (`tole-desktop-try-macos-aarch64`) and Linux
x86_64 (`tole-desktop-try-linux-x86_64`). There is no Windows build: the live
host has no Windows transport yet. There is no Intel Mac build.

Start a build: Actions, "Rune Desktop Build", "Run workflow", pick the branch.
(A push of a tag `desktop-v*` starts it too, and so does a pull request that
changes the workflow file.) When it is green, open the run and download the
artifact `tole-desktop-try-macos-aarch64` (a GitHub login is needed), or:

```sh
gh run download <run-id> -R codecoradev/tole -n tole-desktop-try-macos-aarch64
```

Artifacts are kept for 14 days. The browser download is a zip holding one
`tole-desktop-try-macos-aarch64.tar.gz` (`gh run download` may already have
unpacked the zip into a folder of that name: then skip the `unzip`) (a tar keeps the executable bit, a zip
does not).

## 2. Unpack and allow it to run

```sh
cd ~/Downloads
unzip tole-desktop-try-macos-aarch64.zip      # skip if the browser already unzipped it
tar -xzf tole-desktop-try-macos-aarch64.tar.gz
cd tole-desktop-try-macos-aarch64
shasum -a 256 -c SHA256SUMS                    # tole: OK, tole-desktop-rune: OK (integrity only)
cat BUILD-INFO.txt                             # the commit, rustc and versions
```

`tar` keeps the executable bit, so no `chmod` is needed; if the files are not
executable anyway (for example after a re-zip), run
`chmod +x tole tole-desktop-rune`.

The binaries are **not signed or notarized**. A file that came from a browser
download carries the `com.apple.quarantine` attribute, and Gatekeeper may refuse
to run an unsigned program that has it ("cannot be opened because the developer
cannot be verified" or "is damaged"). If that happens, remove the attribute from
the folder, once. `SHA256SUMS` is inside the same archive, so it shows the files
were not damaged, not that they are the ones the run built: to check that,
compare the hashes with the ones the run's "Package" step printed in its log.



```sh
xattr -dr com.apple.quarantine .
```

(If the file was fetched with `gh run download` there may be no quarantine
attribute at all and this step is not needed. Either way it is harmless. Whether
macOS asks for anything else on your version is not known to the author.)

## 3. Put `tole` on `PATH` (or leave it beside the window)

The window looks for `tole` first next to `tole-desktop-rune` and then in the
directories of `PATH` that are absolute. Running from the unpacked folder, as
below, finds the `tole` beside it, so nothing has to be installed. To also use
the same `tole` from a shell:

```sh
export PATH="$PWD:$PATH"        # absolute; a relative PATH entry is ignored by the window
tole --version
```

Do not rely on an older `tole` already on your `PATH`: the one beside the window
wins, which is the point (the two come from the same commit).

## 4. Run

Start it **from a terminal, inside a project folder** (not from Finder):

```sh
export TOLE_BASE_URL=https://api.openai.com/v1   # any OpenAI-compatible endpoint
export TOLE_MODEL=gpt-4o-mini
export TOLE_API_KEY=...
cd ~/path/to/a/project
~/Downloads/tole-desktop-try-macos-aarch64/tole-desktop-rune
```

- The current folder is the window's first working folder and the serve's
  workspace. It must not be `/` or your home folder: the window then opens and
  says it cannot use the folder, and starts nothing. Start it from the terminal: a double click in Finder is not tested here
  (expect Gatekeeper to ask first, and expect the window to refuse a folder that
  is `/` or your home folder).
- The serve is started by the window and inherits your shell's environment
  (the code removes only `TOLE_SERVE_TOKEN`), so the provider variables above
  reach it. A `tole serve` that is already running for your user is attached to,
  not replaced, and keeps the environment it was started with. The provider
  variables are those of `tole` itself, see the main README, "Quickstart".
- Only `--help` and `--version` are read from the command line. `--version`
  prints `tole-desktop-rune 0.0.0`: the desktop workspace has not got a release
  number, use `BUILD-INFO.txt` to say which build you have.
- Closing the window ends the app and leaves the `tole serve` running (so
  automations and running turns continue). It prints one line starting
  `tole-desktop-rune: closed:` on stderr. To stop the serve the window
  started, find it with `ps -eo pid,command | grep 'tole serve --socket'` (it
  runs as `<dir>/tole serve --socket <path> --token-fd 0 --workspace <dir>`) and
  `kill` that one pid. Do not use `pkill -f "tole serve"`: it also matches your
  other `tole serve` processes and would end their running turns.

## 5. What to expect

Taken from the hand-check list in the README ("Hand-check on a Mac"); each line
is what the code and its headless tests say should happen, not something
observed in a window yet:

- The window opens at once in "starting", then settles to connected, with the
  sidebar counts (approvals, skills and tools, automations). A count reads `?`
  until it was read, never `0`.
- "New task" starts a session in the folder and adds a row to the sidebar; at
  most three tasks are open in a window. A task takes a prompt, shows Stop while
  it runs, and closing its tab leaves it running.
- Approvals lists a request a task waits on; "Allow once" sends it once and moves
  it to Decided.
- Automations shows the jobs; a switch pauses or resumes one only when the serve
  answers.
- Skills and tools reads both tabs; Refresh reads them again. Approving a skill
  or trusting a tool stays a terminal command (`tole skills approve`,
  `tole plugin approve`).
- With `tole` removed from both places, the notice says no binary was found and
  offers no button that does nothing.
- The window should not redraw while idle (Activity Monitor: CPU near 0). This
  was never measured; it is one of the things to check.

## 6. Not built yet

From `desktop/README.md` (this list is not exhaustive: `docs/epics.md`, row
"UI stack", names more parts still to build); do not report these as bugs:

- the sidebar has no session index (only the tasks open in this window), so a
  past task cannot be opened from it;
- the rail's usage gauge is unknown, and a task row shows no time and no preview;
- the task page's side panel (Files, Changes, History, Usage) and attachments
  are not drawn;
- no Windows build and no Intel Mac build; no signing or notarization.

The R2 and R3 gates (the owner's Mac: input and frame times) are still open, see
`docs/design/desktop/rune-spike.md`; `cargo run --profile perf -p
tole-rune-harness --bin task_r3` in `desktop/` measures R3, and needs a Rust
toolchain.

## 7. Reporting problems

Open an issue in `codecoradev/tole` (or comment on the Rune epic #1378) and include:

- `BUILD-INFO.txt` from the folder (the commit and versions),
- your macOS version and chip,
- the exact commands you ran and the folder you ran them from,
- everything the window printed on stderr (run it from the terminal, as above),
- for a window that looks wrong, a screenshot; for a window that is stuck,
  whether the `tole serve` is running (`ps -eo pid,command | grep 'tole serve --socket'`).

Do not paste your `TOLE_API_KEY`.

## 8. Decisions that are the owner's

This workflow makes build artifacts for a person to try. It does not:

- sign or notarize the binaries (needs an Apple Developer identity and its
  secrets in CI),
- build an `.app` bundle, a `.dmg` or a `.pkg`,
- create a GitHub Release or publish anywhere (the `v*` tags of `release.yml`
  are for `tole` only; a `desktop-v*` tag only starts this build),
- choose a version number or an auto-update path for the desktop.

Each of those is an owner decision and needs its own change; none is done here.
