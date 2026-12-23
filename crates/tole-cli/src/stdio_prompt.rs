//! The plain-terminal approval prompt (`tole run`, `chat`, `resume`): the
//! action summary (#1041) first, then the tool's own text, the input and a y/N
//! question. Every value printed is neutralized to one safe line.

use std::io::{self, BufRead, Write};

use tole_core::approval::{ToolRequest, Verdict};
use tole_core::secrets::process_secrets;

use crate::approver::{Offer, PromptAnswer, PromptFn};
use crate::config_trust::sanitize;

/// Preview of the tool input shown in the approval prompt. HEAD **and**
/// TAIL are kept (cora MAJOR, 2026-09-19): a head-only cut could hide a
/// dangerous path/command suffix beyond the preview from the human
/// approver, weakening the fail-closed gate. Short scalar fields (paths,
/// commands — the security-relevant values) stay fully visible; only
/// oversized blobs lose their middle. The full input always lives in the
/// durable session log; `tole status` is the audit surface.
const INPUT_PREVIEW_HEAD: usize = 400;
const INPUT_PREVIEW_TAIL: usize = 400;

fn input_preview(input: &serde_json::Value) -> String {
    let rendered = input.to_string();
    let total = rendered.chars().count();
    if total <= INPUT_PREVIEW_HEAD + INPUT_PREVIEW_TAIL {
        return rendered;
    }
    let head: String = rendered.chars().take(INPUT_PREVIEW_HEAD).collect();
    let tail: String = rendered.chars().skip(total - INPUT_PREVIEW_TAIL).collect();
    let skipped = total - INPUT_PREVIEW_HEAD - INPUT_PREVIEW_TAIL;
    format!("{head}… (+{skipped} more chars)…{tail}")
}

/// One printed value on one line: control, bidi and invisible characters
/// (see [`sanitize`]) and a newline become visible `\u{hex}` escapes.
fn one_line(text: &str) -> String {
    sanitize(text).replace('\n', "\\u{a}")
}

/// The prompt text. The `does:` line is the summary's sentence (what the call
/// does and its effect), built by code and redacted like the TUI's and
/// `serve`'s; a request without a summary shows only the tool's `what:` text,
/// as this prompt always did. The tier is the request's own.
pub fn render(req: &ToolRequest<'_>) -> String {
    render_offer(req, None)
}

/// [`render`] with the "always" line and answer when `offer` is set (#1490):
/// the exact pattern and where it is saved are shown, neutralized like the rest.
pub fn render_offer(req: &ToolRequest<'_>, offer: Option<&Offer>) -> String {
    let always = offer.map_or(String::new(), |o| {
        format!(
            "always: [a] saves `{}` to {} and runs this call\n",
            one_line(&o.pattern),
            one_line(&o.saves_to)
        )
    });
    let question = if offer.is_some() { "[y/a/N]" } else { "[y/N]" };
    let does = req.summary.as_ref().map_or(String::new(), |s| {
        format!(
            "does:  {}\n",
            one_line(&s.finalized(&process_secrets()).sentence())
        )
    });
    format!(
        "\n── approval required ──────────────────────────\ntool:  {} [{}]\n{does}what:  {}\ninput: {}\n{always}allow? {question} ",
        one_line(req.tool),
        req.risk.as_str(),
        one_line(&req.description),
        one_line(&input_preview(req.input)),
    )
}

/// Ask over `out` / `input`: a prompt that could not be written (the human
/// never saw it), EOF, a read error or anything but `y` / `yes` is Deny (fail
/// closed).
pub fn ask(req: &ToolRequest<'_>, input: &mut impl BufRead, out: &mut impl Write) -> Verdict {
    match ask_offer(req, None, input, out) {
        PromptAnswer::Once => Verdict::Allow,
        _ => Verdict::Deny,
    }
}

/// [`ask`] with the "always" answer (`a`) when `offer` is set; without an
/// offer `a` is an invalid answer, so a denial.
pub fn ask_offer(
    req: &ToolRequest<'_>,
    offer: Option<&Offer>,
    input: &mut impl BufRead,
    out: &mut impl Write,
) -> PromptAnswer {
    if write!(out, "{}", render_offer(req, offer))
        .and_then(|()| out.flush())
        .is_err()
    {
        return PromptAnswer::Deny;
    }
    let mut line = String::new();
    if matches!(input.read_line(&mut line), Ok(0) | Err(_)) {
        return PromptAnswer::Deny;
    }
    match line.trim().to_ascii_lowercase().as_str() {
        "y" | "yes" => PromptAnswer::Once,
        "a" | "always" if offer.is_some() => PromptAnswer::Always,
        _ => PromptAnswer::Deny,
    }
}

/// Drops the complete lines waiting at the terminal; `false`, a denial, when it
/// reported end of file (Ctrl+D, as at the prompt itself) or never ran dry. The
/// controlling terminal is opened a second time, non-blocking, so stdin's own
/// flags do not change. Best effort: nothing is dropped when there is no
/// controlling terminal, and text typed without Enter stays in the line the
/// human still has to submit.
#[cfg(unix)]
fn discard_typed_ahead() -> bool {
    use std::os::unix::fs::OpenOptionsExt;
    let tty = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY)
        .open("/dev/tty");
    tty.map_or(true, drain)
}

/// No non-blocking terminal read in std here: typed-ahead input stays.
#[cfg(not(unix))]
fn discard_typed_ahead() -> bool {
    true
}

/// Reads until nothing is waiting (an error, `WouldBlock` included, ends it);
/// `false` at end of file. Bounded, so a flood cannot hold the prompt back; a
/// read returns one line, and with more than the bound still waiting it is
/// `false` too, so that no line of a long paste answers the prompt.
#[cfg(unix)]
fn drain(mut from: impl io::Read) -> bool {
    let mut buf = [0u8; 4096];
    for _ in 0..256 {
        match from.read(&mut buf) {
            Ok(0) => return false,
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return true,
        }
    }
    false
}

#[cfg(all(test, unix))]
#[path = "../tests/unit/stdio_prompt_drain_tests.rs"]
mod drain_tests;

/// Production prompt: prints the request to stdout, reads y/N from stdin.
pub struct StdioPrompt;

impl PromptFn for StdioPrompt {
    fn prompt(&self, req: &ToolRequest<'_>) -> Verdict {
        ask(req, &mut io::stdin().lock(), &mut io::stdout())
    }

    fn prompt_offer(&self, req: &ToolRequest<'_>, offer: Option<&Offer>) -> PromptAnswer {
        // "Always" changes the owner's config, so it is offered only to a human
        // who sees the pattern: stdin AND stdout are terminals. Otherwise an
        // `a` is just a denial (the prompt reads `[y/N]`, never `[y/a/N]`).
        let offer = offer.filter(|_| {
            io::IsTerminal::is_terminal(&io::stdin()) && io::IsTerminal::is_terminal(&io::stdout())
        });
        // A line typed before the prompt was shown must not accept "always".
        if offer.is_some() && !discard_typed_ahead() {
            return PromptAnswer::Deny;
        }
        ask_offer(req, offer, &mut io::stdin().lock(), &mut io::stdout())
    }

    fn note(&self, text: &str) {
        println!("{}", one_line(text));
    }
}
