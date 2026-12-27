//! Messages from the turn thread to the UI ([`Msg`]) and how the app turns one
//! into transcript lines and state changes.

use crate::{App, Kind, Pending, TurnEnd};

pub enum Msg {
    Text(String),
    Reasoning(String),
    Tool(String),
    /// A finished tool call; collapsing/diff styling happen in the transcript.
    ToolResult {
        ok: bool,
        preview: String,
    },
    Approval(Pending),
    Done(TurnEnd),
}

impl App {
    pub fn on_msg(&mut self, m: Msg) {
        let lines = match m {
            Msg::Text(t) => {
                self.saw_text = true;
                self.transcript.push(Kind::Text, &t)
            }
            Msg::Reasoning(t) => self.transcript.push(Kind::Reasoning, &t),
            Msg::Tool(t) => self.transcript.line(Kind::Tool, &t),
            Msg::ToolResult { ok, preview } => self.transcript.tool_result(ok, &preview),
            Msg::Approval(mut p) => {
                if let Some(text) = p.notice.take() {
                    self.note(&format!("  {text}"));
                    return;
                }
                if self.approval.is_some() {
                    // One prompt at a time (#1544): a second request while
                    // one is open is denied (dropping it denies), never put
                    // in place of the one the human is reading.
                    let tool = p.request.text().to_string();
                    drop(p);
                    self.note(&format!("  denied (another approval is open): {tool}"));
                    return;
                }
                let mut v = self.transcript.flush();
                let tag = if p.request.is_destructive() {
                    "destructive"
                } else {
                    "write"
                };
                let note = p.request.note().map_or(String::new(), |n| format!("{n} "));
                let asked = format!("? {tag}: {note}{}", p.request.text());
                v.extend(self.transcript.line(Kind::Note, &asked));
                self.approval = Some(p);
                // Only a frame that shows this request lets `a` answer it.
                self.drawn_always.borrow_mut().take();
                self.confirm_always = false;
                self.await_first_frame();
                v
            }
            Msg::Done(end) => {
                self.running = false;
                let prompt = self.turn_prompt.take();
                self.approval = None;
                self.footer_stale = true;
                self.images_stale = std::mem::take(&mut self.images_in_flight);
                let mut v = self.transcript.flush();
                let left = std::mem::take(&mut self.leftover);
                if matches!(end, TurnEnd::Final(_)) {
                    // steering that arrived too late runs next, ahead of the queue
                    self.queue.splice(0..0, left);
                } else {
                    self.return_queue(left);
                }
                match end {
                    TurnEnd::Final(text) if !self.saw_text => {
                        v.extend(self.transcript.line(Kind::Text, &text))
                    }
                    TurnEnd::Final(_) => {}
                    TurnEnd::Cancelled => {
                        v.extend(self.transcript.line(Kind::Note, "(turn cancelled)"))
                    }
                    TurnEnd::Stopped(m) => {
                        // The failed prompt is made the editor's newest
                        // history entry (a steer or a queued follow-up may
                        // have entered history since, #1544): name the way
                        // back to it (#1524).
                        if let Some(p) = &prompt {
                            self.editor.remember(p);
                        }
                        v.extend(self.transcript.line(
                            Kind::Note,
                            &format!("({m}) — Up, Enter resends the last prompt"),
                        ))
                    }
                }
                v
            }
        };
        self.out.extend(lines);
    }
}
