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
| `fetched_at` | when it was fetched (UTC, RFC 3339); `null` when the fetch failed |
| `truncated` | the page text was cut (by the fetch cap or the 2 MiB matcher cap) |
| `reason` | why it is `none`: `quote too short to verify`, `quote too long`, `no matching passage`, or `fetch failed: <cause>` |

A failed fetch is a `none` that says so, never a guess. When the page text was
cut, a `none` says the quote may lie beyond the cut: `web_fetch` returns at
most 20,000 characters of a page, so a quote deep in a long page can be a
false `none`.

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
  "not" lands here, so read `matched_quote` before you rely on it.
- **`none`**: anything else. A quote under 4 words or 20 characters is refused
  (too short to prove anything), one over 400 words is refused, never cut.

Limits: no Unicode normalisation (a decomposed accent differs from the composed
one), and a lane that flattens a page to one line (the direct lane does for
HTML) gives the paragraph rule nothing to work with; it bites on text that
keeps its blank lines. The known secrets of the
session are redacted from the page text and the quote before matching, so a
matched quote never holds one.

## The `[quote | URL]` convention

Every factual claim in a discussion outcome or a mission summary that cites a
page ends with one receipt: `[quote | URL]`, where the quote is the tool's
`matched_quote` (not the model's paraphrase) and the URL is its `url`. Cite
only a `full` result that way. A `partial` result may be cited with the
passage the page actually says, and a `none` is not a citation: drop the claim
or say it is unverified. Rendering one clickable link per receipt is up to the
face. Status: the tool and the matcher are implemented; the prompts of
`discuss` and of missions do not ask for the convention yet.
