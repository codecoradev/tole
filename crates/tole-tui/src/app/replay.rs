//! Session replay (#1524): after `/new`, `/resume`, `/fork` or `/tree`
//! switched the session, the host answers with the bounded tail of the new
//! session's log and it lands in the transcript as committed scrollback, in
//! the live view's compact style. Nothing is re-run: the lines say what
//! happened, they do not hand anything back to the model.

use crate::{App, Kind, ReplayLine};

impl App {
    /// Render the replay lines the host answered with (empty: nothing).
    pub fn replay(&mut self, lines: &[ReplayLine]) {
        if lines.is_empty() {
            return;
        }
        let mut out = self.transcript.flush();
        self.transcript.end_answer();
        out.extend(self.transcript.line(
            Kind::Note,
            &format!(
                "(replay: the last {} line(s) of the session log)",
                lines.len()
            ),
        ));
        for l in lines {
            match l {
                ReplayLine::User(t) => {
                    out.extend(self.transcript.line(Kind::User, &format!("> {t}")))
                }
                ReplayLine::Text(t) => {
                    out.extend(self.transcript.push(Kind::Text, t));
                    out.extend(self.transcript.flush());
                    self.transcript.end_answer();
                }
                ReplayLine::Tool { ok, summary } => {
                    let line = if *ok {
                        summary.clone()
                    } else {
                        summary.replacen("▸ ", "✗ ", 1)
                    };
                    out.extend(self.transcript.line(Kind::Tool, &line));
                }
            }
        }
        self.out.extend(out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_renders_the_live_style_and_nothing_when_empty() {
        let mut app = App::default();
        app.replay(&[]);
        assert!(app.take_out().is_empty());

        app.replay(&[
            ReplayLine::User("hello".into()),
            ReplayLine::Tool {
                ok: false,
                summary: "▸ write_file out.txt".into(),
            },
            ReplayLine::Text("done".into()),
        ]);
        let out = app.take_out();
        let texts: Vec<&str> = out.iter().map(|o| o.text.as_str()).collect();
        assert_eq!(texts[0], "(replay: the last 3 line(s) of the session log)");
        assert!(texts.contains(&"> hello"), "{texts:?}");
        assert!(texts.contains(&"✗ write_file out.txt"), "{texts:?}");
        assert!(texts.contains(&"done"), "{texts:?}");
        assert_eq!(
            out.iter().find(|o| o.text == "> hello").unwrap().kind,
            Kind::User
        );
        assert_eq!(
            out.iter()
                .find(|o| o.text == "✗ write_file out.txt")
                .unwrap()
                .kind,
            Kind::Tool
        );
        // A successful tool keeps the live view's arrow.
        let mut app = App::default();
        app.replay(&[ReplayLine::Tool {
            ok: true,
            summary: "▸ read_file a.rs".into(),
        }]);
        let out = app.take_out();
        assert!(out.iter().any(|o| o.text == "▸ read_file a.rs"), "{out:?}");
    }

    #[test]
    fn a_multiline_answer_is_committed_whole() {
        let mut app = App::default();
        app.replay(&[ReplayLine::Text("one\ntwo".into())]);
        let texts: Vec<String> = app.take_out().into_iter().map(|o| o.text).collect();
        // [0] is the replay note; the answer's two lines follow, and the
        // tail did not stay partial.
        assert_eq!(&texts[1..], ["one", "two"]);
    }

    /// #1544: an answer with an unclosed fence styles only itself; the next
    /// replayed answer is text again, and so is one after a live answer
    /// that left a fence open.
    #[test]
    fn an_unclosed_fence_does_not_style_the_next_replayed_answer() {
        let mut app = App::default();
        let _ = app.transcript.push(Kind::Text, "```\nlive code\n");
        app.take_out();
        app.replay(&[
            ReplayLine::Text("first\n```\ncode".into()),
            ReplayLine::Tool {
                ok: true,
                summary: "▸ read_file a.rs".into(),
            },
            ReplayLine::Text("second".into()),
        ]);
        let out = app.take_out();
        let kind = |t: &str| out.iter().find(|o| o.text.trim() == t).unwrap().kind;
        assert_eq!(kind("first"), Kind::Text, "{out:?}");
        assert_eq!(kind("code"), Kind::Code, "{out:?}");
        assert_eq!(kind("second"), Kind::Text, "{out:?}");
    }
}
