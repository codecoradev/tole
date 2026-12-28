//! Receipts (#1046): deterministic quote matching, no LLM and no network.
//!
//! [`match_quote`] checks a claimed quote against already-extracted page
//! text. Both sides are normalised to word tokens (lower case, punctuation
//! and quote glyphs dropped, ligatures folded, line-end hyphenation joined,
//! zero-width characters ignored; but a number keeps its sign, `%`, currency
//! symbol and `,` / `.` digit separators, so `-5`, `$5`, `5%` and `1,000` are
//! never `5`, `€5` or `1.000`). Then:
//!
//! - `full`: the quote's tokens occur verbatim, contiguously and in order,
//!   inside one paragraph (a blank line is a boundary a quote cannot cross
//!   unless it has the same boundary itself; a sign, currency or percent
//!   token attached to the run's edge number belongs to the number, so a
//!   run that clips `-5` or `5%` down to `5` is not full);
//! - `partial`: not verbatim, but a window of one paragraph aligns with at
//!   least [`PARTIAL_MIN_PERMILLE`] of the quote (Dice score of the token
//!   LCS against the span it covers); a changed number or a dropped "not"
//!   lands here, so a human must read `matched_quote`;
//! - `none`: anything else, including a quote below [`MIN_QUOTE_TOKENS`] /
//!   [`MIN_QUOTE_CHARS`] or above [`MAX_QUOTE_TOKENS`] (refused, never
//!   truncated) and an empty text.
//!
//! Text over [`MAX_TEXT_BYTES`] is cut and flagged `text_truncated`. The
//! quote must come from the source, so `matched_quote` is always a span of
//! the source text (whitespace collapsed, invisible characters shown as
//! `\u{..}` escapes), never the claimed quote. Limits: no Unicode
//! normalisation (a decomposed accent differs from the composed one) and a
//! hyphen that ends a line joins its halves.

mod preview;
mod tool;
pub use tool::VerifyQuoteTool;

use crate::sanitize::sanitize_one_line;
use serde::Serialize;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;

/// A quote needs at least this many word tokens ...
pub const MIN_QUOTE_TOKENS: usize = 4;
/// ... and at least this many normalised characters.
pub const MIN_QUOTE_CHARS: usize = 20;
/// A longer quote is refused.
pub const MAX_QUOTE_TOKENS: usize = 400;
/// Text beyond this many bytes is not searched.
pub const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;
/// Minimum similarity (per mille) of a `partial` match.
pub const PARTIAL_MIN_PERMILLE: u16 = 750;
const MAX_QUOTE_BYTES: usize = 8 * 1024;
const MAX_OUT_CHARS: usize = 2 * MAX_QUOTE_BYTES;
/// Work bound of the `partial` search, in table cells (quote words x window
/// words): about 65 windows for a 400-word quote, tens of thousands for a
/// 15-word one.
const MAX_ALIGN_CELLS: usize = 16_000_000;
const PREFILTER_PERMILLE: usize = 600;
const BOUNDARY: u32 = 0;
const UNKNOWN: u32 = u32::MAX;

/// How far the source supports the quote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Support {
    Full,
    Partial,
    None,
}

/// The verdict of [`match_quote`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QuoteMatch {
    pub supported: Support,
    /// The passage of the source text that matched (never the claimed quote).
    pub matched_quote: Option<String>,
    /// 1000 for `full`, the alignment score for `partial`, else 0.
    pub similarity: u16,
    /// Why `supported` is `none`.
    pub reason: Option<&'static str>,
    /// The text was longer than [`MAX_TEXT_BYTES`] and was cut.
    pub text_truncated: bool,
}

struct Tok {
    id: u32,
    start: usize,
    end: usize,
    chars: usize,
}

fn fold(c: char, out: &mut String) {
    match c {
        '\u{FB00}' => out.push_str("ff"),
        '\u{FB01}' => out.push_str("fi"),
        '\u{FB02}' => out.push_str("fl"),
        '\u{FB03}' => out.push_str("ffi"),
        '\u{FB04}' => out.push_str("ffl"),
        '\u{FB05}' | '\u{FB06}' => out.push_str("st"),
        _ => out.extend(c.to_lowercase()),
    }
}

/// Characters that neither end nor change a word.
fn ignorable(c: char) -> bool {
    matches!(c, '\u{00AD}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206F}' | '\u{FEFF}'
        | '\u{0300}'..='\u{036F}')
}

type Chars<'a> = std::iter::Peekable<std::str::CharIndices<'a>>;

/// Line breaks `c` stands for: `\n`, a lone `\r`, U+0085 and U+2028 are one,
/// U+2029 is a paragraph break (two); the `\r` of `\r\n` counts nothing.
fn line_breaks(c: char, next: Option<char>) -> u32 {
    match c {
        '\r' => (next != Some('\n')) as u32,
        '\n' | '\u{85}' | '\u{2028}' => 1,
        '\u{2029}' => 2,
        _ => 0,
    }
}

/// Symbols that change what a number says: currency, percent.
fn is_symbol(c: char) -> bool {
    matches!(c, '$' | '\u{A2}'..='\u{A5}' | '%' | '\u{2030}' | '\u{20A0}'..='\u{20CF}')
}

/// The rest of the text after a hyphen that ends a line (one newline, then a
/// lower-case letter), when `c` is such a hyphen inside a word.
fn hyphen_join<'a>(c: char, in_word: bool, it: &Chars<'a>) -> Option<Chars<'a>> {
    if !in_word || !matches!(c, '-' | '\u{2010}' | '\u{2011}') {
        return None;
    }
    let (mut look, mut lines) = (it.clone(), 0);
    while let Some(&(_, x)) = look.peek() {
        if !x.is_whitespace() {
            break;
        }
        look.next();
        lines += line_breaks(x, look.peek().map(|&(_, y)| y));
    }
    (lines == 1 && look.peek().is_some_and(|&(_, x)| x.is_lowercase())).then_some(look)
}

/// Word tokens of `s` (a number keeps its sign, `%`, currency symbol and
/// digit separators as part of what it says); a whitespace run with two line breaks is a
/// [`BOUNDARY`]. `intern` gives quote words ids; other words are `UNKNOWN`.
fn tokenize(s: &str, ids: &mut HashMap<String, u32>, intern: bool) -> Vec<Tok> {
    let mut toks: Vec<Tok> = Vec::new();
    let (mut word, mut ws, mut we, mut nl) = (String::new(), 0, 0, 0);
    let mut it = s.char_indices().peekable();
    let flush = |word: &mut String,
                 ws,
                 we,
                 nl: &mut u32,
                 toks: &mut Vec<Tok>,
                 ids: &mut HashMap<String, u32>| {
        if word.is_empty() {
            return;
        }
        if *nl >= 2 && toks.last().is_some_and(|t| t.id != BOUNDARY) {
            toks.push(Tok {
                id: BOUNDARY,
                start: ws,
                end: ws,
                chars: 0,
            });
        }
        *nl = 0;
        let next = ids.len() as u32 + 1;
        let id = if intern {
            *ids.entry(word.clone()).or_insert(next)
        } else {
            ids.get(word.as_str()).copied().unwrap_or(UNKNOWN)
        };
        toks.push(Tok {
            id,
            start: ws,
            end: we,
            chars: word.chars().count(),
        });
        word.clear();
    };
    while let Some((i, c)) = it.next() {
        let n = c.len_utf8();
        if ignorable(c) {
            if !word.is_empty() {
                we = i + n;
            }
        } else if c.is_alphanumeric() {
            if word.is_empty() {
                ws = i;
            }
            fold(c, &mut word);
            we = i + n;
        } else if is_symbol(c)
            || (word.is_empty()
                && matches!(c, '-' | '+' | '\u{2212}')
                && it.peek().is_some_and(|&(_, x)| x.is_numeric()))
        {
            // a symbol or a leading sign is a token of its own, so `-5`, `$5`
            // and `5%` are never `5`
            flush(&mut word, ws, we, &mut nl, &mut toks, ids);
            word.push(if c == '\u{2212}' { '-' } else { c });
            flush(&mut word, i, i + n, &mut nl, &mut toks, ids);
        } else if matches!(c, ',' | '.')
            && word.ends_with(|x: char| x.is_numeric())
            && it.peek().is_some_and(|&(_, x)| x.is_numeric())
        {
            word.push(c); // a digit separator: `1,000` is not `1.000`
            we = i + n;
        } else if matches!(c, '\'' | '\u{2019}' | '\u{2018}' | '\u{02BC}')
            && !word.is_empty()
            && it.peek().is_some_and(|&(_, x)| x.is_alphanumeric())
        {
            // an apostrophe inside a word: "don't" and "don’t" are one token
        } else if let Some(rest) = hyphen_join(c, !word.is_empty(), &it) {
            it = rest; // a hyphen that ends a line joins the word to the next line's
        } else {
            flush(&mut word, ws, we, &mut nl, &mut toks, ids);
            nl += line_breaks(c, it.peek().map(|&(_, x)| x));
        }
    }
    flush(&mut word, ws, we, &mut nl, &mut toks, ids);
    toks
}

/// First index where `pat` occurs in `hay` (KMP, linear in both).
fn find(pat: &[u32], hay: &[u32]) -> Option<usize> {
    let mut fail = vec![0usize; pat.len()];
    let mut k = 0;
    for i in 1..pat.len() {
        while k > 0 && pat[i] != pat[k] {
            k = fail[k - 1];
        }
        k += (pat[i] == pat[k]) as usize;
        fail[i] = k;
    }
    k = 0;
    for (i, &h) in hay.iter().enumerate() {
        while k > 0 && h != pat[k] {
            k = fail[k - 1];
        }
        k += (h == pat[k]) as usize;
        if k == pat.len() {
            return Some(i + 1 - k);
        }
    }
    None
}

/// `(lcs, first, last)` of the best alignment of `a` into `b`.
fn align(a: &[u32], b: &[u32]) -> (usize, usize, usize) {
    let w = b.len() + 1;
    let mut t = vec![0u16; (a.len() + 1) * w];
    for i in 1..=a.len() {
        for j in 1..w {
            t[i * w + j] = if a[i - 1] == b[j - 1] {
                t[(i - 1) * w + j - 1] + 1
            } else {
                t[(i - 1) * w + j].max(t[i * w + j - 1])
            };
        }
    }
    let (mut i, mut j, mut first, mut last) = (a.len(), b.len(), usize::MAX, 0);
    while i > 0 && j > 0 {
        if a[i - 1] == b[j - 1] {
            first = j - 1;
            last = last.max(j - 1);
            i -= 1;
            j -= 1;
        } else if t[(i - 1) * w + j] >= t[i * w + j - 1] {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    (t[a.len() * w + b.len()] as usize, first, last)
}

/// A passage as it is shown: one line, invisible characters visible.
fn one_line(passage: &str) -> String {
    let joined = passage.split_whitespace().collect::<Vec<_>>().join(" ");
    sanitize_one_line(&joined)
        .chars()
        .take(MAX_OUT_CHARS)
        .collect()
}

/// Is this token's source text a number (it starts with a numeric char)?
fn number_token(tok: &Tok, src: &str) -> bool {
    src[tok.start..tok.end]
        .chars()
        .next()
        .is_some_and(char::is_numeric)
}

/// Is this token's source text one sign character (`-`, `+`, U+2212)?
fn sign_token(tok: &Tok, src: &str) -> bool {
    let mut it = src[tok.start..tok.end].chars();
    matches!(it.next(), Some('-' | '+' | '\u{2212}')) && it.next().is_none()
}

/// Is this token's source text one symbol character (currency, percent)?
fn symbol_token(tok: &Tok, src: &str) -> bool {
    let mut it = src[tok.start..tok.end].chars();
    it.next().is_some_and(is_symbol) && it.next().is_none()
}

/// A verdict whose passage is still a byte range of the text.
struct Found {
    supported: Support,
    passage: Option<Range<usize>>,
    similarity: u16,
    reason: Option<&'static str>,
    text_truncated: bool,
}

fn none(reason: &'static str, text_truncated: bool) -> Found {
    Found {
        supported: Support::None,
        passage: None,
        similarity: 0,
        reason: Some(reason),
        text_truncated,
    }
}

/// Match `quote` against `text` (see the module docs). Never panics, bounded
/// in time and memory by the `MAX_*` limits.
pub fn match_quote(quote: &str, text: &str) -> QuoteMatch {
    let m = locate(quote, text);
    QuoteMatch {
        supported: m.supported,
        matched_quote: m.passage.map(|p| one_line(&text[p])),
        similarity: m.similarity,
        reason: m.reason,
        text_truncated: m.text_truncated,
    }
}

fn locate(quote: &str, text: &str) -> Found {
    let mut cut = text.len().min(MAX_TEXT_BYTES);
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let (text, truncated) = (&text[..cut], cut < text.len());
    if quote.len() > MAX_QUOTE_BYTES {
        return none("quote too long", truncated);
    }
    let mut ids = HashMap::new();
    let mut q = tokenize(quote, &mut ids, true);
    while q.last().is_some_and(|t| t.id == BOUNDARY) {
        q.pop();
    }
    if q.first().is_some_and(|t| t.id == BOUNDARY) {
        q.remove(0);
    }
    let qf: Vec<u32> = q
        .iter()
        .filter(|t| t.id != BOUNDARY)
        .map(|t| t.id)
        .collect();
    if qf.len() > MAX_QUOTE_TOKENS {
        return none("quote too long", truncated);
    }
    if qf.len() < MIN_QUOTE_TOKENS || q.iter().map(|t| t.chars).sum::<usize>() < MIN_QUOTE_CHARS {
        return none("quote too short to verify", truncated);
    }
    let t = tokenize(text, &mut ids, false);
    let tid: Vec<u32> = t.iter().map(|x| x.id).collect();
    let qid: Vec<u32> = q.iter().map(|x| x.id).collect();
    if let Some(i) = find(&qid, &tid) {
        let last = i + qid.len() - 1;
        // a sign or symbol token just outside the run changes what the run's
        // edge number says (#1523): the quote claims `5` where the text says
        // `-5` or `5%`, so the run clips the number's own sign or unit token
        let left = i > 0
            && number_token(&q[0], quote)
            && (sign_token(&t[i - 1], text) || symbol_token(&t[i - 1], text));
        let right = i + qid.len() < t.len()
            && number_token(&q[qid.len() - 1], quote)
            && symbol_token(&t[i + qid.len()], text);
        if left || right {
            // the passage shown to the human includes the clipped token
            let (s, e) = (
                if left { t[i - 1].start } else { t[i].start },
                if right {
                    t[i + qid.len()].end
                } else {
                    t[last].end
                },
            );
            let toks = qid.len() + usize::from(left) + usize::from(right);
            return Found {
                supported: Support::Partial,
                passage: Some(s..e),
                similarity: (2000 * qid.len() / (qid.len() + toks)) as u16,
                reason: None,
                text_truncated: truncated,
            };
        }
        return Found {
            supported: Support::Full,
            passage: Some(t[i].start..t[last].end),
            similarity: 1000,
            reason: None,
            text_truncated: truncated,
        };
    }
    match fuzzy(&qf, &t, &tid) {
        Some((score, s, e)) => Found {
            supported: Support::Partial,
            passage: Some(s..e),
            similarity: score,
            reason: None,
            text_truncated: truncated,
        },
        None => none("no matching passage", truncated),
    }
}

/// Best window of one paragraph for `qf`: `(per mille, start, end)` bytes.
fn fuzzy(qf: &[u32], t: &[Tok], tid: &[u32]) -> Option<(u16, usize, usize)> {
    let n = qf.len();
    let local: HashMap<u32, usize> = qf.iter().fold(HashMap::new(), |mut m, &x| {
        let k = m.len();
        m.entry(x).or_insert(k);
        m
    });
    let mut qc = vec![0u32; local.len()];
    qf.iter().for_each(|x| qc[local[x]] += 1);
    let loc: Vec<usize> = tid
        .iter()
        .map(|x| local.get(x).copied().unwrap_or(usize::MAX))
        .collect();
    let width = n + n / 2 + 2;
    let mut cands: Vec<(usize, usize, usize, bool)> = Vec::new(); // (covered, start, width, edge)
    let mut seg = 0;
    while seg < t.len() {
        let end = (seg..t.len())
            .find(|&i| tid[i] == BOUNDARY)
            .unwrap_or(t.len());
        let w = width.min(end - seg);
        let (mut cnt, mut covered) = (vec![0u32; qc.len()], 0usize);
        for i in seg..end {
            if loc[i] != usize::MAX {
                covered += (cnt[loc[i]] < qc[loc[i]]) as usize;
                cnt[loc[i]] += 1;
            }
            if i >= seg + w {
                let o = loc[i - w];
                if o != usize::MAX {
                    cnt[o] -= 1;
                    covered -= (cnt[o] < qc[o]) as usize;
                }
            }
            if i + 1 >= seg + w && covered * 1000 >= n * PREFILTER_PERMILLE {
                let edge = i + 1 == seg + w || i + 1 == end;
                cands.push((covered, i + 1 - w, w, edge));
            }
        }
        seg = end + 1;
    }
    cands.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let (mut picked, mut done) = (BTreeSet::new(), HashSet::new());
    let mut cells = 0;
    let mut best: Option<(u16, usize, usize)> = None;
    // First the best window of each stretch and each paragraph's edges (the
    // only windows that hold a passage there), so that a long page is covered;
    // then, with what is left of the work bound, all their neighbours.
    for neighbours in [false, true] {
        for &(covered, start, w, edge) in &cands {
            // no window from here on can score higher than this
            let bound = (2000 * covered / (n + covered)) as u16;
            if cells >= MAX_ALIGN_CELLS || best.is_some_and(|b| bound <= b.0) {
                break;
            }
            let near = start.saturating_sub(n / 2)..=start + n / 2;
            if picked.range(near).next().is_none() {
                picked.insert(start);
            } else if !(neighbours || edge) {
                continue;
            }
            if !done.insert(start) {
                continue;
            }
            cells += n * w + 64; // and the fixed cost of a small table
            let (lcs, first, last) = align(qf, &tid[start..start + w]);
            if lcs == 0 {
                continue;
            }
            let score = (2000 * lcs / (n + last - first + 1)) as u16;
            if score >= PARTIAL_MIN_PERMILLE && best.is_none_or(|b| score > b.0) {
                best = Some((score, t[start + first].start, t[start + last].end));
            }
        }
    }
    best
}
