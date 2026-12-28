# Receipts: checking a quote against its source (#1046)

A research answer (a `discuss` outcome, a mission summary) cites sources. A
receipt says whether the page a claim cites really contains the words the
claim quotes. The check is plain string matching over the page text: no model
is involved, so it is cheap, repeatable and cannot be talked into agreeing.

## The `verify_quote` tool

`verify_quote(quote, url)` is a ReadOnly tool, registered next to `web_fetch`
on every face and in every lane (a `TOLE_WEB_*` backend, nginjen, the built-in
tools, the direct fetch). It runs the session's own `web_fetch` tool for the
page, with `format: "text"`, so it has no fetch path of its own: the SSRF
guard, robots.txt, the content-type allowlist, the size caps and the refusal of
a URL that carries a secret are that tool's. With no `web_fetch` there is no
`verify_quote`.

It returns:

| field | meaning |
|---|---|
| `supported` | `full`, `partial` or `none` |
| `matched_quote` | the passage of the page that matched (the page's words, not the claimed quote); `null` for `none` |
| `similarity` | 1000 for `full`; for `partial` the alignment score in per mille (750 or more); 0 for `none` |
| `url` | the page the text came from, after redirects |
| `fetched_at` | when it was fetched, or tried when the fetch failed (UTC, RFC 3339) |
| `truncated` | the page text was cut: the lane said so (over 512 KiB; the nginjen lane never cuts, it refuses an answer over 1 MiB), or it passed the 2 MiB matcher cap |
| `reason` | why it is `none`: `quote too short to verify`, `quote too long`, `no matching passage` (with a note that the quote may lie beyond the cut when `truncated`), or `fetch failed: <cause>`; on a `full` it is `null`, or a note that the page text is flattened (below) |

A failed fetch is a `none` that says so, never a guess. When the page text was
cut, a `none` says the quote may lie beyond the cut. The tool searches the
page's whole text, not the first 20,000 characters `web_fetch` returns to the
model (#1519); only the matched passage reaches the model.

The tool is on by default. `verify_quote = false` in the **user** config leaves
it out of every session, on every face (#1519); a project config cannot turn it
off or on.

### How a face shows it

Every live view (the TUI, the `tool_finished` event of `tole serve`, the
`tool_call_update` of ACP) gets the same text instead of the start of the JSON:

```
full: the page says this
“revenue grew 14% in 2023, driven by the new Atlas product”
https://example.com/report
```

`partial` says how alike the passage is, and `none` gives the reason. The page's
words stay on their own line, cut at 175 characters with a `…`, with control and invisible
characters made visible, so a page cannot write the verdict or the URL. The TUI
shows the first line and folds the rest (Ctrl+O). The session log keeps the
whole JSON. The desktop client draws its tool cards from the session log, not
from this event, so it does not show this text yet.

## What the matcher decides

`tole_core::receipts::match_quote` (pure, no network) normalises the quote
and the page text to word tokens: case, punctuation and quote glyphs are
ignored, ligatures are folded, a hyphen that ends a line joins its halves,
zero-width characters are ignored. Then:

- **`full`**: the quote's words occur in order, with nothing in between, inside
  one paragraph of the text. A blank line is a boundary: a quote built from
  the end of one paragraph and the start of the next is not `full`.
- **`partial`**: not verbatim, but a window of one paragraph lines up with the
  quote at 750 per mille or more (twice the longest common word sequence over
  the quote length plus the stretch it covers). A changed number or a dropped
  "not" lands here, so read `matched_quote` before you rely on it. The
  passages that share the most words with the quote are compared first, up to a
  work bound, so on a page that repeats the quote's words very many times in
  another order a `partial` can be missed, a long quote sooner than a short one.
- **`none`**: anything else. A quote under 4 words or 20 characters is refused
  (too short to prove anything), one over 400 words is refused, never cut.

Limits: no Unicode normalisation (a decomposed accent differs from the composed
one). A number keeps its sign, `%`, currency symbol and `,` / `.` digit
separators, so `-5`, `$5`, `5%` and `1,000` never match `5`, `€5`, `5` and
`1.000` as `full`.

### What `full` guarantees, per lane

`full` always means: the quote's words occur contiguously, in order, in the
text the lane returned. It means "inside one paragraph" only where that text
keeps its blank lines, and the lanes differ (read from their code). This is the
text of the instance inside `verify_quote`; what `web_fetch` gives the model is
not changed by it:

| lane | text for an HTML page | paragraph breaks |
|---|---|---|
| direct (`web_fetch` without `web-builtin`) | `html_to_text`: tags become spaces, whitespace collapses | kept: a blank line between blocks |
| built-in (`web-builtin`) | nginjen-lite `text`: the text nodes of the body (not `nav`, `footer`, `header`, `aside`, scripts, styles), whitespace collapses | kept: a blank line between blocks |
| nginjen backend, generic `TOLE_WEB_FETCH_URL` backend | whatever the service returns as `content` (not verifiable from this repository) | unknown |
| any lane, a plain-text, JSON or XML body | the body as served | kept (the matcher sees its blank lines) |

The blocks come from the tags (`tole_core::web::blocks`, #1519): headings,
paragraphs, list items, `div` and the like, and two `<br>` with no text between
them. A table row is one block and its cells are apart by a space, so a quote of
a whole row can be `full`. A quote that runs from a heading into the next
paragraph, or over two list items, is not `full` unless it has a blank line at
the same place. What is not seen, so that a `full` can still span it:

- a block made by CSS only (a `span` shown as a block) and blank lines inside
  `<pre>`;
- broken markup: when the marks would change the words the converter returns, the
  page is searched as one line, as if it had no blocks (in the built-in lane the
  words at the edge of two blocks can then be glued into one); an attribute quote
  that is never closed can hide the edges up to the next quote;
- a backend that returns one long line.

To make a page with no line break at all visible, a `full` over more than 60
words or 400 characters from it carries `reason: "page text is flattened; ..."`;
the verdict is unchanged, and a shorter match, or a page with some edges, can
span blocks without a note. Read `matched_quote` before relying on a `full`.

The instance of the lane inside `verify_quote` returns the page's whole text
(`with_whole_text`), bounded by what the lane reads: 512 KiB of page body
(direct, built-in), 512 KiB of text (generic backend), a 1 MiB answer (nginjen
backend; a larger one is an error). The first three cut a page over 512 KiB, so
a `none` on it can be a false negative; the result says so (`truncated`). A
backend that shortens a page itself and does not tell tole is not visible here.

The page text and the quote are matched as they are: redacting first could make
two different secret values look alike. The returned `matched_quote`, `url` and
error text are redacted with the session's secrets (known values and the secret
shapes) before they are returned. The passage is redacted by what the whole
page shows: when `API_KEY=` stands just before it, the value at its start is
masked too, also when the name stands on the line or in the block before it
(#1519).
This errs on the side of masking: in a plain-text body a word can be masked
because a line above it ends in, say, `bearer` or holds `docker login`. The
verdict does not change. Residual: two such names in a row before the line break
(`--token Bearer`, then the value on the next line) mask the second name and not
the value.

## The `[quote | URL]` convention

Every factual claim in a discussion outcome or a mission summary that cites a
page ends with one receipt: `[quote | URL]`, where the quote is the tool's
`matched_quote` (not the model's paraphrase) and the URL is its `url`. Cite
only a `full` result that way. A `partial` result may be cited with the
passage the page actually says, and a `none` is not a citation: drop the claim
or say it is unverified. Each face prints the answer's text as it is: the URL is
in it, and making it clickable is up to the terminal or editor.

Who is asked for it: a fresh `tole mission` whose registry has `verify_quote`
gets one rule in its pinned prompt, and no mission without the tool does. An
independent participant or helper of a `discuss` run is such a mission, so it
gets the rule the same way. An inline discussion voice, the scribe and the
checker have no tools, so their prompts do not ask: they could only invent a
receipt. A session started before the rule keeps the prompt in its header.
