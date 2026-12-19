//! Sample tasks for a window with no serve behind it: scripts of the model's
//! events (`TaskEvent`) read by a `TaskSim`. The text is sample data, not words
//! of the interface: every status, mark, label and colour a scene shows is what
//! the model makes of it.

use tole_desktop_model::task::{
    ApprovalInfo, PanelFile, PanelUsage, PlanItem, PlanStatus, TaskEvent, UserKind,
};

use super::sim::TaskSim;

/// A script of events with their entry numbers counted for the caller.
#[derive(Debug, Default)]
pub struct Script {
    seq: u64,
    pub events: Vec<TaskEvent>,
}

impl Script {
    pub fn new() -> Self {
        Script::default()
    }

    fn next(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    /// The owner's prompt.
    pub fn said(mut self, text: &str) -> Self {
        let seq = self.next();
        self.events.push(TaskEvent::UserMessage {
            seq,
            text: text.to_owned(),
            images: 0,
            kind: UserKind::Prompt,
        });
        self
    }

    /// The owner's note to a running turn.
    pub fn note(mut self, text: &str) -> Self {
        let seq = self.next();
        self.events.push(TaskEvent::UserMessage {
            seq,
            text: text.to_owned(),
            images: 0,
            kind: UserKind::Steer,
        });
        self
    }

    /// A call and, when `ok` is known, how it ended.
    pub fn tool(mut self, tool: &str, target: &str, ok: Option<bool>) -> Self {
        let id = format!("call-{}", self.seq + 1);
        let seq = self.next();
        self.events.push(TaskEvent::ToolIntent {
            seq,
            id: id.clone(),
            tool: tool.to_owned(),
            target: Some(target.to_owned()),
        });
        if let Some(ok) = ok {
            let seq = self.next();
            self.events.push(TaskEvent::ToolSettled {
                seq,
                intent_id: id,
                ok,
            });
        }
        self
    }

    pub fn plan(mut self, items: &[(&str, PlanStatus)]) -> Self {
        let seq = self.next();
        let items = items
            .iter()
            .map(|(text, status)| PlanItem {
                text: (*text).to_owned(),
                status: *status,
            })
            .collect();
        self.events.push(TaskEvent::PlanUpdated { seq, items });
        self
    }

    /// Tole's final answer, Markdown.
    pub fn answer(mut self, text: &str) -> Self {
        let seq = self.next();
        self.events.push(TaskEvent::AnswerEntry {
            seq,
            text: text.to_owned(),
        });
        self
    }

    /// The answer still being written.
    pub fn draft(mut self, text: &str) -> Self {
        self.events.push(TaskEvent::TextDelta {
            text: text.to_owned(),
        });
        self
    }

    /// A turn is running (or is not).
    pub fn busy(mut self, on: bool) -> Self {
        self.events.push(TaskEvent::Ready { busy: on });
        self
    }

    pub fn event(mut self, event: TaskEvent) -> Self {
        self.events.push(event);
        self
    }

    /// A task whose history this script is.
    pub fn sim(self, look_only: bool) -> TaskSim {
        let mut sim = TaskSim::new(look_only);
        sim.feed(self.events);
        sim
    }
}

/// A short history with a folded group of steps and a Markdown answer.
pub fn finished() -> Script {
    Script::new()
        .said("Sort the invoices from March into one folder per supplier.")
        .tool("read_file", "inbox/march/0001.pdf", Some(true))
        .tool("read_file", "inbox/march/0002.pdf", Some(true))
        .tool("move_file", "suppliers/acme/0001.pdf", Some(true))
        .answer(
            "## Done\n\nI sorted **12 invoices** into 3 folders:\n\n- `acme`: 5\n- `birch`: 4\n- `corvid`: 3\n\n1. Nothing was deleted.\n2. Two files had no supplier and stayed where they were.\n\n> Ask me to undo it any time.\n\n```\nsuppliers/acme/0001.pdf\n```",
        )
        .busy(false)
}

/// The folder of the scenes whose task has one: a folder the owner added.
pub const FOLDER_NAME: &str = "Invoices";
pub const FOLDER_PATH: &str = "/home/o/Invoices";

/// A task that wrote one report, as the board of the moments draws it.
pub fn wrote_report() -> Script {
    Script::new()
        .said("Write this week's report.")
        .tool("read_file", "notes/week.md", Some(true))
        .tool(
            "write_file",
            "Documents/Reports/Weekly report.txt",
            Some(true),
        )
        .answer("I wrote the report and saved it in your Reports folder.")
        .busy(false)
}

/// A task that wrote `n` files into one folder: more than the card lists.
pub fn wrote_many(n: usize) -> Script {
    let mut script = Script::new().said("Split the ledger into one file per month.");
    for at in 1..=n {
        script = script.tool(
            "write_file",
            &format!("ledger/month-{at:02}.csv"),
            Some(true),
        );
    }
    script.answer("Done: one file per month.").busy(false)
}

/// A task that only read: nothing changed, so the Changes tab is truly empty.
pub fn only_read() -> Script {
    Script::new()
        .said("What is in the inbox?")
        .tool("read_file", "inbox/march/0001.pdf", Some(true))
        .answer("Twelve invoices.")
        .busy(false)
}

/// A turn under way: a plan, a group of steps and an answer being written.
pub fn working() -> Script {
    Script::new()
        .said("Draft a reply to the landlord about the broken heater.")
        .plan(&[
            ("Read the lease", PlanStatus::Completed),
            ("Find the repair clause", PlanStatus::InProgress),
            ("Write the letter", PlanStatus::Pending),
        ])
        .tool("read_file", "documents/lease.pdf", Some(true))
        .tool("read_file", "documents/emails/landlord.txt", None)
        .busy(true)
}

/// A history of `pairs` prompts and answers, to prove that only the rows near
/// the screen are built.
pub fn long(pairs: usize) -> Script {
    let mut script = Script::new();
    for n in 0..pairs {
        script = script
            .said(&format!("Question number {n}: what does file {n} say?"))
            .answer(&format!(
                "File {n} says **hello**.\n\n- first point of {n}\n- second point of {n}"
            ));
    }
    script.busy(false)
}

/// Text from outside that must never do anything but read as text.
pub fn hostile() -> Script {
    Script::new()
        .said(
            "evil \u{202e}txt.exe\u{202c} \u{0007}bell \u{200b}zero\nsecond line \
             \u{ad}soft \u{2800}braille \u{3164}filler \u{e0041}tag \u{206a}swap",
        )
        .tool(
            "read_file\u{202e}",
            "..\\..\\secret\u{0000}.txt\u{2066}\u{2800}\u{e0041}",
            Some(false),
        )
        .answer(
            "Click [the invoice](https://evil.invalid/pay) or https://evil.invalid/auto \
             now.\n\n![tracker](https://evil.invalid/pixel.png)\n\n<a href=\"https://evil.invalid\">raw html</a>\n\n\
             | a | b |\n|---|---|\n| 1 | 2 |\n\n- [ ] a task\n\nbidi: \u{202e}gnp.exe\u{202c} end",
        )
        .busy(false)
}

/// A turn that waits for the owner's OK.
pub fn waiting() -> Script {
    working().event(TaskEvent::ApprovalRequested(ApprovalInfo {
        id: "ok-1".to_owned(),
        tool: "write_file".to_owned(),
        summary: Some("Save the letter as documents/reply.txt".to_owned()),
    }))
}

/// A history in which the last step did not work.
pub fn failed() -> Script {
    Script::new()
        .said("Copy the report to the shared drive.")
        .tool("read_file", "reports/q3.xlsx", Some(true))
        .tool("copy_file", "shared/q3.xlsx", Some(false))
        .answer("I could not copy it: the shared drive refused the write.")
        .busy(false)
}

/// The turn under way, with the answer being written.
pub fn writing() -> Script {
    working().draft("I found the repair clause in section 9")
}

/// The turn under way, after the owner sent a note to it.
pub fn noted() -> Script {
    working().note("Use the formal tone, please.")
}

/// A task whose only changes were made by programs: nothing to list, two to
/// count.
pub fn ran_programs() -> Script {
    Script::new()
        .said("Sort the lines of the notes.")
        .tool("run_command", "sort notes/b.md", Some(true))
        .tool("run_command", "rm notes/c.md", Some(true))
        .answer("Done.")
        .busy(false)
}

/// A task that wrote, edited and deleted files, ran a program, and had a write
/// refused: what the Changes tab lists and what it only counts.
pub fn edited() -> Script {
    Script::new()
        .said("Tidy the notes folder and write a summary.")
        .tool("read_file", "notes/a.md", Some(true))
        .tool("write_file", "notes/summary.md", Some(true))
        .tool("edit_file", "notes/a.md", Some(true))
        .tool("delete_file", "notes/old.md", Some(true))
        .tool("write_file", "notes/refused.md", Some(false))
        .tool("run_command", "sort notes/b.md", Some(true))
        .said("Now add a title to the summary.")
        .tool("edit_file", "notes/summary.md", Some(true))
        .answer("Done.")
        .busy(false)
}

/// File names, prompts and a change whose words from outside must read as text
/// in the panel.
pub fn hostile_panel() -> Script {
    let evil = "evil \u{202e}txt.exe\u{202c} \u{0007}bell \u{200b}zero\nsecond \
                \u{ad}soft \u{2800}braille \u{3164}filler \u{e0041}tag \u{206a}swap";
    Script::new()
        .said(evil)
        .tool("write_file", evil, Some(true))
        .tool("edit_file", "../../etc/passwd\u{202e}gnp.exe", Some(true))
        .answer("ok")
        .busy(false)
}

/// A prompt and a file name made of nothing but invisible marks: once cleaned
/// they are empty, and the panel must not draw a blank row for either.
pub fn unnamed_panel() -> Script {
    Script::new()
        .said("\u{2800}\u{3164}")
        .tool("write_file", "\u{2800}\u{3164}", Some(true))
        .tool("edit_file", "notes/a.md", Some(true))
        .answer("ok")
        .busy(false)
}

/// Sample words a failed read of the panel carries (the serve's own, which the
/// model cleans like any other).
pub const FAILED_READ: &str = "the serve did not answer";
pub const NOT_CONNECTED: &str = "the serve is not connected";

/// Files a serve that could list them would give the panel.
pub fn panel_files() -> Vec<PanelFile> {
    let named = |path: &str, bytes: u64, time_ms: u64| PanelFile {
        path: path.to_owned(),
        bytes: Some(bytes),
        time_ms: Some(time_ms),
        action: None,
    };
    vec![
        named("2026-06-invoice-01.pdf", 48_200, 6),
        named("2026-06-invoice-02.pdf", 51_900, 5),
        named("2026-07-invoice-01.pdf", 47_000, 4),
        named("scan 0412.pdf", 1_250_000, 3),
        PanelFile {
            path: "scan 0413.pdf".to_owned(),
            bytes: None,
            time_ms: None,
            action: None,
        },
    ]
}

pub fn panel_usage() -> PanelUsage {
    PanelUsage {
        prompt_tokens: Some(41_250),
        completion_tokens: Some(3_104),
        context_permille: Some(480),
        cost_micros: Some(12_345),
    }
}

/// File names from outside that must read as text: an override, a zero-width
/// character, a control sequence, and a name of nothing but invisible marks.
pub fn hostile_files() -> Vec<PanelFile> {
    [
        "a\u{202e}b.txt",
        "x\u{200b}y\n\u{1b}[31mz",
        "\u{2800}\u{3164}",
    ]
    .map(|path| PanelFile {
        path: path.to_owned(),
        bytes: Some(1),
        time_ms: Some(1),
        action: None,
    })
    .to_vec()
}
