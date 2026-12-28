//! Keeps the block boundaries of an HTML page in its text (#1519). The
//! HTML-to-text converters collapse all whitespace, so a heading, a paragraph
//! and a list item end up on one line; `verify_quote` must not take a quote
//! that runs from one of them into the next for one passage. [`with_blocks`]
//! puts a marker character into the HTML at every block edge, lets the
//! converter run, and turns the markers into blank lines. Only the whole text
//! for a host-side reader is built this way; the text a model gets is not.

/// A private-use character: valid in HTML, not whitespace, in no real page. A
/// page that has it gets one more boundary, which can only cost it a `full`.
const EDGE: char = '\u{10FFFD}';

/// Blocks whose content is text: the edge goes inside, next to the tag, where
/// the parser keeps it in place.
const INNER: [&str; 40] = [
    "address",
    "article",
    "blockquote",
    "caption",
    "center",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hgroup",
    "hr",
    "legend",
    "li",
    "main",
    "menu",
    "ol",
    "optgroup",
    "option",
    "p",
    "pre",
    "search",
    "section",
    "summary",
    "textarea",
    "title",
    "ul",
    "xmp",
];

/// Blocks that a converter may drop, and tables, where text between the cells
/// would be moved: the edge goes outside.
const OUTER: [&str; 5] = ["aside", "footer", "header", "nav", "table"];

/// The text `convert` makes of `html`, one paragraph per block, with a blank
/// line between two blocks. A table row is one block and its cells are apart
/// by a space; so are two lines at a `<br>`, and two `<br>` with no text
/// between them are a block edge. With an edge the text ends with a line
/// break, so a page of one block does not look flattened.
///
/// In broken markup a parser can treat the text around a marker differently
/// and drop or add some of it. The marked text is used only when it says what
/// the converter says without markers; if not, that text is returned as it is.
pub fn with_blocks(html: &str, convert: impl Fn(&str) -> String) -> String {
    let (plain, text) = (convert(html), convert(&mark(html)));
    let said = |t: &str| {
        t.chars()
            .filter(|c| !c.is_whitespace() && *c != EDGE)
            .collect::<String>()
    };
    if !text.contains(EDGE) || said(&plain) != said(&text) {
        return plain;
    }
    let blocks = text.split(EDGE).map(str::trim).filter(|b| !b.is_empty());
    blocks.collect::<Vec<_>>().join("\n\n") + "\n"
}

fn mark(html: &str) -> String {
    let lower = html.to_ascii_lowercase(); // same byte offsets
    let mut out = String::with_capacity(html.len() + html.len() / 4);
    let mut at = 0; // copied so far
    let mut row = false; // the next cell starts a row
    let mut br = false; // no text since the last `<br>`
    while let Some(i) = lower[at..].find('<').map(|i| at + i) {
        let words = lower[at..i].replace("&nbsp;", "");
        br &= words.trim().is_empty();
        out.push_str(&html[at..i]);
        let rest = &lower[i..];
        let close = rest.starts_with("</");
        let name = tag_name(&rest[1 + usize::from(close)..]);
        let end = match name {
            _ if rest.starts_with("<!--") => comment_end(rest),
            "" => Some(1), // a `<` of the text
            "script" | "style" if !close => rest.find(&format!("</{name}")),
            _ => tag_end(rest),
        };
        let Some(end) = end.map(|n| i + n) else {
            at = i; // never closed: the converter decides
            break;
        };
        let edge = |out: &mut String, yes: bool| {
            if yes {
                out.push(EDGE);
            }
        };
        let (inner, outer) = (INNER.contains(&name), OUTER.contains(&name));
        edge(&mut out, (inner && close) || (outer && !close));
        out.push_str(&html[i..end]);
        edge(&mut out, (inner && !close) || (outer && close));
        match name {
            "tr" | "table" if !close => row = true,
            "td" | "th" if !close => out.push(if std::mem::take(&mut row) { EDGE } else { ' ' }),
            "br" => {
                out.push(if br { EDGE } else { ' ' });
                br = true;
            }
            _ => {}
        }
        at = end;
    }
    out.push_str(&html[at..]);
    out
}

/// The name at the start of `s`, empty when there is none.
fn tag_name(s: &str) -> &str {
    if !s.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return "";
    }
    let end = s.find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>');
    &s[..end.unwrap_or(s.len())]
}

/// Where the comment at the start of `s` ends (`-->`, or `--!>` as browsers do).
fn comment_end(s: &str) -> Option<usize> {
    let mut ends = s.match_indices('>').map(|(n, _)| n);
    let end = ends.find(|&n| s[..n].ends_with("--") || s[..n].ends_with("--!"));
    end.map(|n| n + 1)
}

/// Where the tag at the start of `s` ends; a `>` in a quoted attribute value
/// does not end it.
fn tag_end(s: &str) -> Option<usize> {
    let mut at = 0;
    loop {
        let i = at + s[at..].find(['>', '='])?;
        if s.as_bytes()[i] == b'>' {
            return Some(i + 1);
        }
        let value = s[i + 1..].trim_start();
        at = s.len() - value.len();
        match value.chars().next() {
            // an open quote: end at the next `>`, as without quotes
            Some(q @ ('"' | '\'')) => at += value[1..].find(q).map_or(1, |n| n + 2),
            _ => at += value.find(|c: char| c.is_ascii_whitespace() || c == '>')?,
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/web_blocks_tests.rs"]
mod tests;
