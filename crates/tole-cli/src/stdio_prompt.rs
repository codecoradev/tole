//! The plain-terminal approval prompt (`tole run`, `chat`, `resume`): the
//! action summary (#1041) first, then the tool's own text, the input and a y/N
//! question. Every value printed is neutralized to one safe line.

use std::io::{self, BufRead, Write};

use tole_core::approval::{ToolRequest, Verdict};
use tole_core::secrets::process_secrets;

use crate::approver::{Offer, PromptAnswer, PromptFn};
use crate::config_trust::sanitize;
#[cfg(unix)]
use crate::typed_ahead::settle;

/// No such terminal calls in std on Windows: typed-ahead input stays.
#[cfg(not(unix))]
fn settle(_: &mut impl BufRead) -> Result<usize, &'static str> {
    Ok(0)
}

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
    format!("{}{}", request(req, offer), question(offer))
}

/// The question, printed last: an answer counts only once it is on the screen.
fn question(offer: Option<&Offer>) -> &'static str {
    match offer {
        Some(_) => "allow? [y/a/N] ",
        None => "allow? [y/N] ",
    }
}

fn request(req: &ToolRequest<'_>, offer: Option<&Offer>) -> String {
    let always = offer.map_or(String::new(), |o| {
        format!(
            "always: [a] saves `{}` to {} and runs this call\n",
            one_line(&o.pattern),
            one_line(&o.saves_to)
        )
    });
    let does = req.summary.as_ref().map_or(String::new(), |s| {
        format!(
            "does:  {}\n",
            one_line(&s.finalized(&process_secrets()).sentence())
        )
    });
    format!(
        "\n── approval required ──────────────────────────\ntool:  {} [{}]\n{does}what:  {}\ninput: {}\n{always}",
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
    ask_at(false, req, offer, input, out)
}

/// [`ask_offer`]; with `terminal` (`input` is stdin, at a terminal) what was
/// typed so far is dropped between the request and the question.
fn ask_at(
    terminal: bool,
    req: &ToolRequest<'_>,
    offer: Option<&Offer>,
    input: &mut impl BufRead,
    out: &mut impl Write,
) -> PromptAnswer {
    let mut say = |text: &str| write!(out, "{text}").and_then(|()| out.flush()).is_ok();
    if !say(&request(req, offer)) {
        return PromptAnswer::Deny;
    }
    // The blank line keeps the echo of dropped keys away from the question.
    let note = match terminal.then(|| settle(input)) {
        None => String::new(),
        Some(Ok(0)) => "\n".into(),
        Some(Ok(n)) => format!("\n(dropped {n} line(s) typed before this question)\n"),
        Some(Err(why)) => {
            say(&format!("\ndenied: {why}\n"));
            return PromptAnswer::Deny;
        }
    };
    if !say(&format!("{note}{}", question(offer))) {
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

/// Production prompt: prints the request to stdout, reads y/N from stdin.
pub struct StdioPrompt;

impl PromptFn for StdioPrompt {
    fn prompt(&self, req: &ToolRequest<'_>) -> Verdict {
        match self.prompt_offer(req, None) {
            PromptAnswer::Once => Verdict::Allow,
            _ => Verdict::Deny,
        }
    }

    fn prompt_offer(&self, req: &ToolRequest<'_>, offer: Option<&Offer>) -> PromptAnswer {
        // "Always" changes the owner's config, so it is offered only to a human
        // who sees the pattern: stdin AND stdout are terminals. Otherwise an
        // `a` is just a denial (the prompt reads `[y/N]`, never `[y/a/N]`).
        // Stdin stays locked, so no other prompt reads or drops this answer.
        let mut input = io::stdin().lock();
        let terminal = io::IsTerminal::is_terminal(&input);
        let offer = offer.filter(|_| terminal && io::IsTerminal::is_terminal(&io::stdout()));
        ask_at(terminal, req, offer, &mut input, &mut io::stdout())
    }

    fn note(&self, text: &str) {
        println!("{}", one_line(text));
    }
}
