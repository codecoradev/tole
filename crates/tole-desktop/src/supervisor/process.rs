//! Starting `tole serve` as a child of the desktop.
//!
//! `tole serve --socket <socket> --token-fd 0 --workspace <folder>`: the
//! credential is written into a pipe whose read end becomes the child's
//! standard input, so it is in neither the arguments nor the environment of any
//! process (the environment of the child is also cleared of
//! `TOLE_SERVE_TOKEN`). The child gets its own process group, so a Ctrl-C in
//! the terminal that started the desktop, or the desktop's own exit, does not
//! stop it: closing the window leaves the serve running.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::provider::ProviderEnv;
use super::token::Token;

/// The last lines of its standard error the desktop keeps.
const TAIL_LINES: usize = 20;
/// A line is kept to this many bytes.
const LINE_BYTES: usize = 512;
/// A line is read up to this many bytes before it is cleaned and shortened to
/// [`LINE_BYTES`]: more than a key (512) and a line together, so a key that
/// starts inside the kept part is always read whole. What is beyond is dropped.
const RAW_BYTES: usize = 16 * 1024;

/// A running serve that this desktop started.
pub struct Serve {
    child: Child,
    tail: Arc<Mutex<VecDeque<String>>>,
    /// Set when its standard error has been read to the end.
    drained: Arc<AtomicBool>,
    /// What the serve was given: its key is taken out of what it says.
    provider: Option<Arc<ProviderEnv>>,
}

impl Serve {
    /// Start it. The caller has already checked the directory and decided that
    /// no serve answers there.
    pub fn spawn(
        binary: &Path,
        socket: &Path,
        workspace: &Path,
        cron: bool,
        token: &Token,
    ) -> io::Result<Serve> {
        Serve::spawn_with(binary, socket, workspace, cron, token, None)
    }

    /// [`Serve::spawn`] with the owner's AI service in the child's
    /// environment (and nowhere else: not this process's, not the arguments).
    pub fn spawn_with(
        binary: &Path,
        socket: &Path,
        workspace: &Path,
        cron: bool,
        token: &Token,
        provider: Option<&Arc<ProviderEnv>>,
    ) -> io::Result<Serve> {
        let (reader, mut writer) = io::pipe()?;
        // A token is far below the pipe buffer, so this never blocks; closing
        // the write end is what ends the child's read.
        writer.write_all(token.expose().as_bytes())?;
        drop(writer);

        let mut cmd = Command::new(binary);
        cmd.arg("serve")
            .arg("--socket")
            .arg(socket)
            .args(["--token-fd", "0", "--workspace"])
            .arg(workspace);
        if cron {
            cmd.arg("--cron");
        }
        cmd.current_dir(workspace)
            .env_remove("TOLE_SERVE_TOKEN")
            .stdin(Stdio::from(reader))
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .process_group(0);
        if let Some(provider) = provider {
            provider.apply(&mut cmd);
        }
        let mut child = cmd.spawn()?;
        drop(cmd); // the read end of the pipe is closed in this process
        let stderr = child.stderr.take().expect("stderr is piped");
        let tail = Arc::new(Mutex::new(VecDeque::new()));
        let sink = Arc::clone(&tail);
        let scrubber = provider.cloned();
        let drained = Arc::new(AtomicBool::new(false));
        let drained_flag = Arc::clone(&drained);
        std::thread::Builder::new()
            .name("tole-serve-stderr".into())
            .spawn(move || {
                drain(stderr, &sink, scrubber.as_deref());
                drained_flag.store(true, Ordering::Release);
            })?;
        Ok(Serve {
            child,
            tail,
            drained,
            provider: provider.cloned(),
        })
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// `Some` once it has exited (and is then reaped).
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }

    /// The last lines it wrote to standard error, newest last, with the key
    /// it was given (if any) taken out.
    pub fn last_lines(&self) -> String {
        let lines = self.tail.lock().unwrap_or_else(|p| p.into_inner());
        let said = lines.iter().cloned().collect::<Vec<_>>().join("\n");
        match &self.provider {
            Some(provider) => provider.scrub(&said),
            None => said,
        }
    }

    /// What it said, once it has exited: waits (a few hundred milliseconds at
    /// most) until its standard error has been read to the end, so the last
    /// lines are not missing because the reader was a moment behind.
    pub fn last_lines_after_exit(&self) -> String {
        self.wait_drained(Duration::from_millis(500));
        self.last_lines()
    }

    /// Wait until its standard error has been read to the end, or `wait` has
    /// passed. Whether it was.
    pub fn wait_drained(&self, wait: Duration) -> bool {
        let deadline = Instant::now() + wait;
        while !self.drained.load(Ordering::Acquire) {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        true
    }

    /// Stop it now and reap it.
    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Read standard error to the end, keeping the last lines. It never stops
/// reading early: a serve that cannot write to a full pipe would block.
///
/// Each line is cleaned of the key (`provider`) here, as it arrives, and only
/// then shortened: the tail never holds a raw line, and a key echoed across
/// the length limit is found whole before the cut, or has its start taken off
/// when it straddles the read limit ([`ProviderEnv::scrub_line`]).
fn drain(mut stderr: impl Read, tail: &Mutex<VecDeque<String>>, provider: Option<&ProviderEnv>) {
    let mut chunk = [0u8; 4096];
    let mut line: Vec<u8> = Vec::new();
    let mut read_cut = false;
    let push = |line: &mut Vec<u8>, read_cut: &mut bool| {
        let mut text = String::from_utf8_lossy(line).trim_end().to_owned();
        line.clear();
        if let Some(provider) = provider {
            text = provider.scrub_line(&text, *read_cut);
        }
        *read_cut = false;
        if text.len() > LINE_BYTES {
            let mut end = LINE_BYTES;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            text.truncate(end);
        }
        let text = text.trim_end().to_owned();
        if text.is_empty() {
            return;
        }
        let mut lines = tail.lock().unwrap_or_else(|p| p.into_inner());
        if lines.len() == TAIL_LINES {
            lines.pop_front();
        }
        lines.push_back(text);
    };
    while let Ok(n) = stderr.read(&mut chunk) {
        if n == 0 {
            break;
        }
        for &b in &chunk[..n] {
            if b == b'\n' {
                push(&mut line, &mut read_cut);
            } else if line.len() < RAW_BYTES {
                line.push(b);
            } else {
                read_cut = true;
            }
        }
    }
    push(&mut line, &mut read_cut);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn the_tail_keeps_the_last_lines_and_cuts_a_long_one() {
        let tail = Mutex::new(VecDeque::new());
        let mut input = String::new();
        for i in 0..30 {
            input.push_str(&format!("line {i}\n"));
        }
        input.push_str(&"x".repeat(2000));
        input.push('\n');
        drain(input.as_bytes(), &tail, None);
        let lines = tail.lock().unwrap();
        assert_eq!(lines.len(), TAIL_LINES);
        assert_eq!(lines[TAIL_LINES - 2], "line 29");
        assert_eq!(lines[TAIL_LINES - 1].len(), LINE_BYTES);
    }

    const KEY: &str = "ZQXV-7391-the-owners-key";

    fn provider() -> ProviderEnv {
        let service = tole_desktop_model::AiService::OpenAi;
        ProviderEnv::new(&service, tole_desktop_model::Secret::new(KEY))
    }

    fn kept(input: &str) -> Vec<String> {
        let tail = Mutex::new(VecDeque::new());
        drain(input.as_bytes(), &tail, Some(&provider()));
        let lines = tail.lock().unwrap();
        lines.iter().cloned().collect()
    }

    #[test]
    fn a_key_across_the_length_limit_leaves_no_part_of_itself() {
        // The key starts 10 bytes before the cut at LINE_BYTES and ends beyond it.
        let line = format!("{}{KEY}{}\n", "a".repeat(LINE_BYTES - 10), "b".repeat(100));
        for text in kept(&line) {
            assert!(!text.contains("ZQXV") && !text.contains(KEY), "{text}");
            assert!(text.starts_with("aaaa") && text.len() <= LINE_BYTES);
        }
        assert_eq!(kept(&line).len(), 1);
    }

    #[test]
    fn a_key_across_the_read_limit_leaves_no_part_of_itself() {
        // Many whole keys shrink to a short marker each, so the partial key at
        // the read limit would land inside the kept part if it were left.
        let long = format!("ZQXV{}", "k".repeat(500));
        let service = tole_desktop_model::AiService::OpenAi;
        let p = ProviderEnv::new(&service, tole_desktop_model::Secret::new(&long));
        let line = format!("{}{}{long}\n", long.repeat(32), "x".repeat(100));
        assert!(line.len() > RAW_BYTES);
        let tail = Mutex::new(VecDeque::new());
        drain(line.as_bytes(), &tail, Some(&p));
        let lines = tail.lock().unwrap();
        assert_eq!(lines.len(), 1);
        assert!(
            !lines[0].contains("ZQXV") && !lines[0].contains("kkkkkkkk"),
            "{}",
            lines[0]
        );
        assert!(lines[0].contains("«key»"));
    }

    #[test]
    fn the_tail_holds_only_cleaned_lines_and_whole_keys_become_a_marker() {
        let lines = kept(&format!("one {KEY} two {KEY}\nnext\n"));
        assert_eq!(lines, ["one «key» two «key»", "next"]);
    }

    #[test]
    fn the_token_reaches_the_child_on_stdin_and_not_in_its_arguments_or_environment() {
        let _turn = crate::supervisor::fake::spawn_guard();
        let dir = std::env::temp_dir().join(format!("tdproc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("seen");
        // A stand-in for `tole`: records what it was given, then exits.
        let script = dir.join("tole");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\n{{ cat; echo; echo \"ARGS: $*\"; env; }} > {}\n",
                out.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let token = Token::generate().unwrap();
        std::env::set_var("TOLE_SERVE_TOKEN", "from-the-parent-environment");
        let mut serve = Serve::spawn(&script, &dir.join("s.sock"), &dir, true, &token).unwrap();
        std::env::remove_var("TOLE_SERVE_TOKEN");
        for _ in 0..200 {
            if serve.try_wait().unwrap().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let seen = std::fs::read_to_string(&out).unwrap();
        let (stdin_part, rest) = seen.split_once("ARGS: ").unwrap();
        assert_eq!(
            stdin_part.trim(),
            token.expose(),
            "the token arrives on stdin"
        );
        assert!(
            !rest.contains(token.expose()),
            "not in the arguments or environment"
        );
        assert!(
            rest.contains("serve --socket") && rest.contains("--token-fd 0"),
            "{rest}"
        );
        assert!(rest.contains("--cron"));
        assert!(
            !rest.contains("TOLE_SERVE_TOKEN"),
            "the parent's token variable is cleared"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
